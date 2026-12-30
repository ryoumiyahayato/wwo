use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_clock::MINUTES_PER_DAY;

fn advance_days(world: &mut InitialWorld, n: i64) {
    world.advance_migrated_domains(n * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
}

const SPAIN: &str = "organization:gov_kingdom_of_spain";
const KING: &str = "person:historical_alfonso_xiii";
const REGENT: &str = "person:historical_maria_cristina";
const MAJORITY_MINUTE: i64 = 866 * MINUTES_PER_DAY; // 1902-05-17

#[test]
fn opening_titles_and_effective_signatures_are_distinct() {
    let b = WorldBootstrap::load().unwrap();
    let w = b.create_sovereign("british_isles_1900").unwrap();
    let count = w.named_people().count();
    for (id, gov) in &w.regime.governance.0 {
        let roles = w.government_mandate(id).unwrap();
        assert!(roles.head_of_state.into_iter().chain(roles.cabinet_chiefs.iter().copied())
            .all(|p| w.serves_government(id, p)), "{id}");
        assert_eq!(roles.signatory, gov.cabinet().leader.as_deref().filter(|p| w.government_signatory(id,p)), "{id}");
    }
    let uk = w.government_mandate("organization:historical_uk_government").unwrap();
    assert_eq!(uk.head_of_state, Some("person:historical_victoria"));
    assert_eq!(uk.cabinet_chiefs, ["person:historical_salisbury"]);
    assert_eq!(uk.signatory, Some("person:historical_salisbury"));
    let jp = w.government_mandate("organization:gov_empire_of_japan").unwrap();
    assert_eq!(jp.head_of_state, Some("person:historical_meiji"));
    assert_eq!(jp.signatory, jp.head_of_state);
    assert_eq!(jp.cabinet_chiefs, ["person:historical_yamagata_aritomo"]);
    let qing = "organization:gov_qing_empire";
    let roles = w.government_mandate(qing).unwrap();
    assert_eq!(roles.head_of_state, Some("person:historical_guangxu"));
    assert_eq!(roles.signatory, Some("person:historical_cixi"));
    assert_ne!(w.hereditary_predecessor(qing), Some("person:historical_cixi"));
    assert_eq!(w.hereditary_predecessor(qing), Some("person:historical_guangxu"));
    assert_eq!(w.government_mandate("organization:gov_austria_hungary").unwrap().cabinet_chiefs.len(), 2);
    assert_eq!(w.government_mandate("organization:gov_sweden_norway_union").unwrap().cabinet_chiefs.len(), 2);
    assert_eq!(w.government_mandate("organization:gov_congo_free_state").unwrap().head_of_state, None);
    assert_eq!(count, w.named_people().count());
}

#[test]
fn reigning_monarch_resumes_after_the_signer_dies_only_with_actual_control() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::Percent;
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("german_empire").unwrap();
    let id = OrgId::new("organization:gov_qing_empire").unwrap();
    let raw = id.as_str();
    let emperor = "person:historical_guangxu";
    let signer = "person:historical_cixi";
    let law = w.regime_government(raw).unwrap().clauses();
    assert!(w.government_signatory(raw, signer));
    let dead = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
        &w.character, signer, "regression: vacancy while the monarch is still in office").unwrap();
    w.settle_person_death(signer, w.clock.snapshot().total_minutes).unwrap();
    w.character = dead;
    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.head_of_state, Some(emperor));
    assert_eq!(roles.signatory, None);
    let slots = w.org_registry.live(&id).unwrap().factions().len();
    for slot in 0..slots {
        w.org_registry.set_discontent(&id, slot, Percent::new(100).unwrap()).unwrap();
    }
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_offices().unwrap();
    assert!(w.org_registry.office_is_acting(&id));
    assert_eq!(w.government_mandate(raw).unwrap().signatory, None);
    assert!(w.regime_government(raw).unwrap().motion.is_none());
    for slot in 0..slots {
        w.org_registry.set_discontent(&id, slot, Percent::new(0).unwrap()).unwrap();
    }
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.advance_offices().unwrap();
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.head_of_state, Some(emperor));
    assert_eq!(roles.signatory, Some(emperor));
    assert!(!roles.acting);
    assert_eq!(w.regime_government(raw).unwrap().clauses(), law);
    assert!(!w.government_signatory(raw, signer));
    w.validate_governance().unwrap();
    w.validate_offices().unwrap();
}

#[test]
fn surviving_cabinet_elects_a_signatory_without_filling_the_vacant_crown() -> io::Result<()> {
    use crate::formal_bootstrap::market_party::OrgId;
    let b = WorldBootstrap::load()?;
    let mut w = b.create("german_empire")?;
    let id = OrgId::new("organization:gov_empire_of_japan")?;
    let raw = id.as_str();
    let sovereign = "person:historical_meiji";
    let law = w.regime_government(raw).unwrap().clauses();
    let dead = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
        &w.character, sovereign, "regression: hereditary vacancy").unwrap();
    w.settle_person_death(sovereign, w.clock.snapshot().total_minutes)?;
    w.character = dead;
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    let count = w.named_people().count();
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_offices()?;
    let gov = w.regime_government(raw).unwrap();
    let m = gov.motion.as_ref().unwrap();
    assert!(m.electorate.is_subset(&gov.cabinet().ministers));
    assert!(m.electorate.contains("person:historical_yamagata_aritomo"));
    assert!(m.alternatives().all(|m| matches!(&m.proposal,
        GovernmentProposal::Transfer { path: PowerTransfer::RoyalAppointment, incoming }
            if incoming.leader.as_ref().is_some_and(|p| gov.cabinet().ministers.contains(p)))));
    assert!(w.org_registry.office_is_acting(&id));
    w.clock.advance_minutes(6 * MINUTES_PER_DAY)?;
    w.advance_offices()?;
    assert!(w.regime_government(raw).unwrap().motion.as_ref().unwrap().carried());
    assert!(w.government_mandate(raw).unwrap().signatory.is_none());
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_offices()?;
    let roles = w.government_mandate(raw).unwrap();
    assert!(roles.head_of_state.is_none() && !roles.acting);
    assert_eq!(roles.cabinet_chiefs, [roles.signatory.unwrap()]);
    assert_eq!(w.hereditary_predecessor(raw), Some(sovereign));
    assert_eq!(w.regime_government(raw).unwrap().clauses(), law);
    assert_eq!(w.named_people().count(), count);
    w.validate_governance()?;
    w.validate_offices()
}

#[test]
fn abdication_with_a_continuing_deputy_survives_the_next_cabinet() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{OfficeCommand, Principal};
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create_sovereign("german_empire").unwrap();
    let id = OrgId::new("organization:gov_german_empire").unwrap();
    let raw = id.as_str();
    let sovereign = w.player.clone();
    let cabinet = w.government_cabinet(raw).unwrap();
    let deputy = cabinet.ministers.first().unwrap().clone();
    let appointee = cabinet.ministers.last().unwrap().clone();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Person(deputy.clone()))).unwrap();
    w.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.signatory, Some(deputy.as_str()));
    assert!(roles.acting && roles.head_of_state.is_none());
    let mut incoming = w.government_cabinet(raw).unwrap().clone();
    incoming.ministers.remove(&appointee);
    incoming.ministers.insert(deputy.clone());
    incoming.leader = Some(appointee.clone());
    w.propose_government_change(raw, &deputy, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment, incoming,
    }).unwrap();
    w.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    w.vote_government_change(raw, &deputy, true).unwrap();
    w.clock.advance_minutes(5 * MINUTES_PER_DAY).unwrap();
    w.advance_constitutions().unwrap();
    let roles = w.government_mandate(raw).unwrap();
    assert!(w.serves_government(raw, &sovereign));
    assert!(roles.head_of_state.is_none());
    assert!(!roles.acting);
    assert_eq!(roles.signatory, Some(appointee.as_str()));
    w.validate_governance().unwrap();
    w.validate_offices().unwrap();
}

#[test]
fn postponed_election_follows_the_blocking_amendment_without_losing_a_month() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("german_empire")?;
    let raw = "organization:gov_united_states_1900";
    let leader = w.government_cabinet(raw).unwrap().leader.clone().unwrap();
    w.clock.advance_minutes(motions::ELECTED_TERM - MINUTES_PER_DAY)?;
    let article = GovernmentProposal::Amend(Amendment::Central(CentralDecision::Monarch));
    w.propose_government_change(raw, &leader, article)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    let gov = w.regime_government(raw).unwrap();
    assert!(gov.deferred_succession);
    let saved = serde_json::to_value(gov)?;
    let restored: Government = serde_json::from_value(saved)?;
    assert!(restored.deferred_succession);
    let electorate = restored.motion.as_ref().unwrap().electorate.clone();
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    for voter in electorate { w.vote_government_change(raw, &voter, false)?; }
    w.clock.advance_minutes(4 * MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    let gov = w.regime_government(raw).unwrap();
    assert!(!gov.deferred_succession);
    let head = gov.motion.as_ref().unwrap();
    assert!(matches!(head.proposal, GovernmentProposal::Transfer { path: PowerTransfer::Election, .. }));
    assert_eq!(head.introduced_minute, w.clock.snapshot().total_minutes);
    let voters = head.electorate.clone();
    let alternatives = head.alternatives().count();
    let id = crate::formal_bootstrap::market_party::OrgId::new(raw)?;
    w.clock.advance_minutes(2 * MINUTES_PER_DAY)?;
    for voter in voters {
        for index in 0..alternatives {
            w.cast_constitution(&id, index, &voter, crate::formal_bootstrap::council::Ballot::Oppose)?;
        }
    }
    w.clock.advance_minutes(4 * MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    assert!(w.regime_government(raw).unwrap().motion.is_none());
    w.validate_governance()
}

#[test]
fn relocation_blocks_a_new_resident_vote_but_keeps_the_lawful_ballot() -> io::Result<()> {
    use crate::{formal_bootstrap::market_party::OrgId, transport::ModeSet};
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let id = OrgId::new("organization:gov_british_isles_1900")?;
    let raw = id.as_str();
    let voter = w.player.clone();
    let plan = w.quote_player_travel("place:paris", ModeSet::ALL)?;
    let duration = plan.arrival_minute() - w.clock.snapshot().total_minutes;
    w.depart_player(plan)?;
    w.advance_migrated_domains(duration, &BTreeMap::new())?;
    assert!(w.can_move_player_home());
    let leader = w.government_cabinet(raw).unwrap().leader.clone().unwrap();
    w.propose_government_change(raw, &leader,
        GovernmentProposal::Amend(Amendment::Property(PropertySystem::StateControl)))?;
    advance_days(&mut w, 2);
    assert!(!w.constitution_options(&id).is_empty());
    w.vote_government_change(raw, &voter, true)?;
    w.move_player_home()?;
    assert!(!w.eligible_resident(raw, w.government_cabinet(raw).unwrap(), &voter));
    assert!(w.constitution_options(&id).is_empty());
    assert!(w.vote_government_change(raw, &voter, false).is_err());
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert!(w.vote_government_change(raw, &voter, false).is_err());
    let voters = w.regime_government(raw).unwrap().motion.as_ref().unwrap().electorate.clone();
    for member in voters {
        if member != voter { w.vote_government_change(raw, &member, true)?; }
    }
    advance_days(&mut w, 4);
    // An arrival between midnights may end the advance precisely at
    // the decision minute, before the next regular end-of-day review.
    w.advance_constitutions()?;
    let motion = w.regime_government(raw).unwrap().motion.as_ref().unwrap();
    assert!(motion.carried() && motion.approvals.contains(&voter));
    w.validate_governance()
}

#[test]
fn refusing_caucus_leaves_the_only_election_nominee_for_a_willing_sponsor() -> io::Result<()> {
    use crate::{formal_bootstrap::market_party::OrgId, org_core::Percent};
    let b = WorldBootstrap::load()?;
    let mut w = b.create("empire_of_japan")?;
    let id = OrgId::new("organization:gov_german_empire")?;
    let raw = id.as_str();
    let leader = w.government_cabinet(raw).unwrap().leader.clone().unwrap();
    approve(&mut w, raw, &leader, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment,
        incoming: Cabinet { leader: Some(leader.clone()), ministers: BTreeSet::new() },
    });
    w.propose_government_change(raw, &leader, GovernmentProposal::Amend(
        Amendment::Head(HeadOfState::PeriodicallyElected)))?;
    w.clock.advance_minutes(2 * MINUTES_PER_DAY)?;
    w.vote_government_change(raw, &leader, true)?;
    w.clock.advance_minutes(4 * MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    assert!(w.regime_government(raw).unwrap().motion.as_ref().unwrap().carried());
    let lead = w.org_registry.live(&id)?.ruling_faction();
    let other = 1 - lead;
    w.org_registry.set_discontent(&id, lead, Percent::new(90)?)?;
    w.org_registry.set_discontent(&id, other, Percent::new(0)?)?;
    let weights = w.support_weights(&id);
    assert!(weights[other] > weights[lead]);
    w.clock.advance_minutes(7 * MINUTES_PER_DAY)?;
    w.advance_constitutions()?;
    let gov = w.regime_government(raw).unwrap();
    let election = gov.motion.as_ref().expect("the willing sponsor must be offered the remaining nominee");
    assert_eq!(election.sponsor, Some(lead));
    assert_eq!(election.alternatives().count(), 1);
    assert!(!w.caucus_accepts(&id, other, &election.proposal));
    assert!(matches!(&election.proposal, GovernmentProposal::Transfer {
        path: PowerTransfer::Election, incoming } if incoming == gov.cabinet()));
    assert!(!election.carried() && !election.electorate.is_empty());
    w.validate_governance()?;
    w.validate_offices()
}

#[test]
fn lone_committee_deputy_needs_a_vote_after_the_titular_officer_dies() -> io::Result<()> {
    use crate::{formal_bootstrap::market_party::OrgId, org_core::Principal};
    let b = WorldBootstrap::load()?;
    let mut w = b.create("empire_of_japan")?;
    let id = OrgId::new("organization:gov_german_empire")?;
    let raw = id.as_str();
    let cabinet = w.government_cabinet(raw).unwrap();
    let titular = cabinet.leader.clone().unwrap();
    let deputy = cabinet.ministers.first().unwrap().clone();
    approve(&mut w, raw, &titular, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment,
        incoming: Cabinet { leader: Some(titular.clone()), ministers: BTreeSet::from([deputy.clone()]) },
    });
    approve(&mut w, raw, &titular, GovernmentProposal::Amend(Amendment::Head(HeadOfState::CommitteeNominee)));
    let mut seat = w.org_registry.office(&id).unwrap().clone();
    seat.acting = Some(Principal::Person(deputy.clone()));
    w.commit_office(&id, seat)?;
    let confirm = |gov: &Government| GovernmentProposal::Transfer {
        path: PowerTransfer::CommitteeSelection, incoming: gov.cabinet().clone(),
    };
    let gov = w.regime_government(raw).unwrap();
    assert!(w.check_government_proposal(raw, gov, &confirm(gov)).is_err());
    let dead = crate::formal_character::political_death(&w.player, &w.identities,
        w.character.day, &w.character, &titular, "regression: committee vacancy").unwrap();
    w.settle_person_death(&titular, w.clock.snapshot().total_minutes)?;
    w.character = dead;
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    let count = w.named_people().count();
    let days = 30 - w.clock.current_day().rem_euclid(30);
    w.clock.advance_minutes(days * MINUTES_PER_DAY)?;
    w.advance_offices()?;
    let gov = w.regime_government(raw).unwrap();
    let m = gov.motion.as_ref().unwrap();
    assert_eq!(m.proposal, confirm(gov));
    assert_eq!(m.electorate, BTreeSet::from([deputy.clone()]));
    assert!(m.sponsor.is_some() && !m.carried());
    w.validate_governance()?;
    w.clock.advance_minutes(6 * MINUTES_PER_DAY)?;
    w.advance_offices()?;
    assert!(w.regime_government(raw).unwrap().motion.as_ref().unwrap().carried());
    assert!(w.org_registry.office_is_acting(&id));
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_offices()?;
    let roles = w.government_mandate(raw).unwrap();
    assert!(!roles.acting);
    assert_eq!(roles.head_of_state, Some(deputy.as_str()));
    assert_eq!(roles.signatory, Some(deputy.as_str()));
    let gov = w.regime_government(raw).unwrap();
    assert!(w.check_government_proposal(raw, gov, &confirm(gov)).is_err());
    assert_eq!(w.named_people().count(), count);
    w.validate_governance()?;
    w.validate_offices()
}

#[test]
fn elected_vacancy_with_a_serving_deputy_can_open_an_early_election() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{OfficeCommand, Principal};
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create_sovereign("united_states_1900").unwrap();
    let id = OrgId::new("organization:gov_united_states_1900").unwrap();
    let raw = id.as_str();
    let deputy = w.government_cabinet(raw).unwrap().ministers.first().unwrap().clone();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Person(deputy.clone()))).unwrap();
    let proposal = GovernmentProposal::Transfer {
        path: PowerTransfer::Election, incoming: w.government_cabinet(raw).unwrap().clone(),
    };
    assert!(w.check_government_proposal(raw, w.regime_government(raw).unwrap(), &proposal).is_err());
    w.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert!(w.government_signatory(raw, &deputy));
    assert!(w.org_registry.office(&id).unwrap().incumbent.is_none());
    w.check_government_proposal(raw, w.regime_government(raw).unwrap(), &proposal).unwrap();
    advance_days(&mut w, 1);
    let motion = w.regime_government(raw).unwrap().motion.as_ref().unwrap();
    assert!(matches!(motion.proposal, GovernmentProposal::Transfer { path: PowerTransfer::Election, .. }));
    let voters = motion.electorate.clone();
    advance_days(&mut w, 2);
    for voter in voters { w.vote_government_change(raw, &voter, true).unwrap(); }
    advance_days(&mut w, 5);
    let gov = w.regime_government(raw).unwrap();
    assert!(gov.motion.is_none());
    assert!(!w.org_registry.office_is_acting(&id));
    assert_eq!(gov.elected_since(), Some(8 * MINUTES_PER_DAY));
    assert!(w.check_government_proposal(raw, gov, &proposal).is_err());
    w.validate_governance().unwrap();
    w.validate_offices().unwrap();
}

#[test]
fn committee_changes_the_ministry_without_restarting_the_presidential_term() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create_sovereign("united_states_1900")?;
    let raw = "organization:gov_united_states_1900";
    let president = w.government_mandate(raw).unwrap().head_of_state.unwrap().to_owned();
    approve(&mut w, raw, &president, GovernmentProposal::Amend(
        Amendment::Central(CentralDecision::VanguardParty)));
    let mut incoming = w.government_cabinet(raw).unwrap().clone();
    let chief = incoming.ministers.pop_first().unwrap();
    incoming.ministers.insert(president.clone());
    incoming.leader = Some(chief.clone());
    approve(&mut w, raw, &president, GovernmentProposal::Transfer {
        path: PowerTransfer::CommitteeSelection, incoming: incoming.clone(),
    });
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.head_of_state, Some(president.as_str()));
    assert_eq!(roles.signatory, Some(chief.as_str()));
    assert_eq!(roles.cabinet_chiefs, [chief.as_str()]);
    let gov = w.regime_government(raw).unwrap();
    let election = GovernmentProposal::Transfer { path: PowerTransfer::Election, incoming };
    assert_eq!(gov.elected_since(), Some(0));
    assert!(w.check_government_proposal(raw, gov, &election).is_err());
    let left = motions::ELECTED_TERM - w.clock.snapshot().total_minutes;
    w.clock.advance_minutes(left)?;
    w.advance_constitutions()?;
    let gov = w.regime_government(raw).unwrap();
    w.check_government_proposal(raw, gov, &election)?;
    assert!(matches!(gov.motion.as_ref().unwrap().proposal,
        GovernmentProposal::Transfer { path: PowerTransfer::Election, .. }));
    w.validate_governance()?;
    w.validate_offices()
}

#[test]
fn royal_ballot_requires_a_live_signature_through_the_decision() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{OfficeCommand, Percent, Principal};
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create_sovereign("german_empire").unwrap();
    let id = OrgId::new("organization:gov_german_empire").unwrap();
    let raw = id.as_str();
    let law = w.regime_government(raw).unwrap().clauses();
    let sovereign = w.player.clone();
    let deputy = w.government_cabinet(raw).unwrap().ministers.first().unwrap().clone();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Person(deputy.clone()))).unwrap();
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.head_of_state, Some(sovereign.as_str()));
    assert_eq!(roles.signatory, Some(deputy.as_str()));
    assert!(roles.acting);
    let motion = GovernmentProposal::Amend(Amendment::Central(CentralDecision::ParliamentaryMajority));
    w.propose_government_change(raw, &deputy, motion.clone()).unwrap();
    w.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    assert!(w.vote_government_change(raw, &sovereign, true).is_err());
    w.vote_government_change(raw, &deputy, true).unwrap();
    for slot in 0..w.org_registry.live(&id).unwrap().factions().len() {
        w.org_registry.set_discontent(&id, slot, Percent::new(100).unwrap()).unwrap();
    }
    let roles = w.government_mandate(raw).unwrap();
    assert_eq!(roles.head_of_state, Some(sovereign.as_str()));
    assert_eq!(roles.control, 0);
    assert_eq!(roles.signatory, None);
    assert!(w.vote_government_change(raw, &deputy, true).is_err());
    w.clock.advance_minutes(4 * MINUTES_PER_DAY).unwrap();
    w.advance_constitutions().unwrap();
    assert!(w.regime_government(raw).unwrap().motion.is_none());
    assert_eq!(w.regime_government(raw).unwrap().clauses(), law);
    assert!(w.propose_government_change(raw, &deputy, motion).is_err());
    w.validate_governance().unwrap();
    w.validate_offices().unwrap();
}

#[test]
fn spanish_regency_preserves_the_title_and_ends_on_the_statutory_birthday() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{Office, Principal};
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create_sovereign("kingdom_of_spain").unwrap();
    let id = OrgId::new(SPAIN).unwrap();
    let king = Principal::Person(KING.into());
    let count = world.named_people().count();
    let clauses = world.regime_government(SPAIN).unwrap().clauses();
    assert_eq!(world.player, REGENT);
    assert!(world.registered_child(REGENT, KING));
    let opening = world.government_mandate(SPAIN).unwrap();
    assert_eq!(opening.head_of_state, Some(KING));
    assert_eq!(opening.signatory, Some(REGENT));
    assert!(opening.acting);
    assert!(world.player_commands_government(SPAIN));
    assert_eq!(world.org_registry.office(&id).unwrap().incumbent.as_ref(), Some(&king));
    assert_eq!(world.org_registry.office_person(&id), Some(REGENT));
    assert!(!world.government_signatory(SPAIN, KING));
    assert!(!world.government_electorate(SPAIN, world.government_cabinet(SPAIN).unwrap(), clauses,
        &GovernmentProposal::Amend(Amendment::Head(HeadOfState::PeriodicallyElected))).contains(KING));
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert!(world.under_regency(SPAIN, KING));
    assert_eq!(world.org_registry.office_person(&id), Some(REGENT));
    world.clock.advance_minutes(MAJORITY_MINUTE - 1).unwrap();
    world.advance_regencies().unwrap();
    assert!(world.player_commands_government(SPAIN));
    world.clock.advance_minutes(1).unwrap();
    let now = world.clock.current_date();
    assert_eq!((now.year, now.month, now.day), (1902, 5, 17));
    world.advance_offices().unwrap();
    assert!(!world.player_commands_government(SPAIN));
    assert!(world.government_signatory(SPAIN, KING));
    let after = world.government_mandate(SPAIN).unwrap();
    assert_eq!(after.head_of_state, Some(KING));
    assert_eq!(after.signatory, Some(KING));
    assert_eq!(after.cabinet_chiefs, ["person:historical_francisco_silvela"]);
    assert!(!after.acting);
    assert_eq!(world.named_people().count(), count);
    assert_eq!(world.regime_government(SPAIN).unwrap().clauses(), clauses);
    let cabinet = world.government_cabinet(SPAIN).unwrap();
    assert_eq!(cabinet.leader.as_deref(), Some(KING));
    assert!(cabinet.ministers.contains(REGENT));
    assert!(cabinet.ministers.contains("person:historical_francisco_silvela"));
    let office = world.org_registry.office(&id).unwrap();
    let saved: Office = serde_json::from_value(serde_json::to_value(office).unwrap()).unwrap();
    assert_eq!(saved.incumbent, Some(king));
    assert!(saved.acting.is_none());
    let government = world.regime_government(SPAIN).unwrap();
    let saved: Government = serde_json::from_value(serde_json::to_value(government).unwrap()).unwrap();
    assert_eq!(&saved, government);
    assert!(saved.regency.is_none());
    world.advance_regencies().unwrap();
    assert_eq!(world.regime_government(SPAIN).unwrap().records.len(), 1);
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn spanish_regent_resignation_cannot_expose_a_minor_signature() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{OfficeCommand, Principal};
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_sovereign("kingdom_of_spain").unwrap();
    let id = OrgId::new(SPAIN).unwrap();
    world.issue_office_command(&id, OfficeCommand::Resign).unwrap();
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert!(world.under_regency(SPAIN, KING));
    assert!(matches!(world.org_registry.office_holder(&id), Some(Principal::Faction(_))));
    assert!(world.government_cabinet(SPAIN).unwrap().leader.is_none());
    assert!(!world.government_signatory(SPAIN, KING));
    assert!(!world.player_commands_government(SPAIN));
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn spanish_regency_expires_on_ratified_reform_without_reinstating_the_king() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_sovereign("kingdom_of_spain").unwrap();
    let reform = HeadOfState::PeriodicallyElected;
    world.propose_government_change(SPAIN, REGENT, GovernmentProposal::Amend(Amendment::Head(reform))).unwrap();
    let voters = world.regime_government(SPAIN).unwrap().motion.as_ref().unwrap().electorate.clone();
    assert!(!voters.contains(KING));
    world.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    for voter in voters {
        world.vote_government_change(SPAIN, &voter, true).unwrap();
    }
    world.clock.advance_minutes(4 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    world.clock.advance_minutes(7 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert_eq!(world.regime_government(SPAIN).unwrap().clauses().head, reform);
    assert!(!world.under_regency(SPAIN, KING));
    assert_eq!(world.government_mandate(SPAIN).unwrap().head_of_state, None);
    let mandate = world.government_mandate(SPAIN).unwrap();
    assert!(mandate.acting);
    assert_eq!(mandate.signatory, Some(REGENT));
    let gov = world.regime_government(SPAIN).unwrap();
    assert_eq!(gov.elected_since(), None);
    let motion = gov.motion.as_ref().unwrap();
    assert_eq!(motion.introduced_minute, world.clock.snapshot().total_minutes);
    assert!(matches!(motion.proposal, GovernmentProposal::Transfer { path: PowerTransfer::Election, .. }));
    assert!(!motion.electorate.contains(KING));
    assert!(!world.government_electorate(SPAIN, gov.cabinet(), gov.clauses(),
        &GovernmentProposal::Amend(Amendment::Property(PropertySystem::StateControl))).contains(KING));
    world.clock.advance_minutes(MAJORITY_MINUTE - 13 * MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert!(!world.government_signatory(SPAIN, KING));
    assert_eq!(world.regime_government(SPAIN).unwrap().clauses().head, reform);
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn spanish_regency_cannot_restore_a_deceased_holder_or_grant_the_parent_the_crown() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let character = crate::formal_character::political_death(&world.player, &world.identities,
        world.character.day, &world.character, KING, "regression: crown vacancy").unwrap();
    world.settle_person_death(KING, world.clock.snapshot().total_minutes).unwrap();
    world.character = character;
    world.clock.advance_minutes(MAJORITY_MINUTE).unwrap();
    world.advance_offices().unwrap();
    assert!(!world.under_regency(SPAIN, KING));
    assert!(!world.government_signatory(SPAIN, REGENT));
    assert!(!world.government_cabinet(SPAIN).unwrap().contains(KING));
    assert_eq!(world.government_mandate(SPAIN).unwrap().head_of_state, None);
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn legacy_constitution_preserves_adopted_article_and_responsors_pending_business() {
    const DE: &str = "organization:gov_german_empire";
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("german_empire").unwrap();
    let ruler = w.government_cabinet(DE).unwrap().leader.clone().unwrap();
    w.propose_government_change(DE, &ruler, GovernmentProposal::Amend(
        Amendment::Central(CentralDecision::ParliamentaryMajority))).unwrap();
    let mut old = w.snapshot();
    let fields = old["regime"]["governance"][DE]["motion"].as_object_mut().unwrap();
    for field in ["session","sponsor","suggested_by"] { fields.remove(field); }
    let restored = b.restore_native(serde_json::from_value(old.clone()).unwrap()).unwrap();
    let pending = restored.regime_government(DE).unwrap().motion.as_ref().unwrap();
    assert!(pending.sponsor.is_some() && !pending.carried());
    old["regime"]["governance"][DE]["motion"]["approvals"] = serde_json::json!([ruler]);
    let mut restored = b.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    let adopted = restored.regime_government(DE).unwrap().motion.as_ref().unwrap();
    assert!(adopted.carried() && adopted.sponsor.is_none());
    assert!(restored.enact_government_change(DE,&ruler).is_err());
    restored.clock.advance_minutes(13 * MINUTES_PER_DAY).unwrap();
    restored.advance_constitutions().unwrap();
    assert_eq!(restored.regime_government(DE).unwrap().clauses().central, CentralDecision::ParliamentaryMajority);
    restored.validate_governance().unwrap();
}

#[test]
fn constitutional_alternatives_share_one_vote_and_distinguish_royal_veto() {
    use crate::formal_bootstrap::{market_party::OrgId, council::Ballot};
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let id = OrgId::new("organization:gov_german_empire").unwrap();
    let raw = id.as_str();
    let cabinet = world.government_cabinet(raw).unwrap().clone();
    let ruler = cabinet.leader.unwrap();
    let minister = cabinet.ministers.first().unwrap();
    let first = GovernmentProposal::Amend(Amendment::Central(CentralDecision::VanguardParty));
    let other = GovernmentProposal::Amend(Amendment::Central(CentralDecision::ParliamentaryMajority));
    world.propose_government_change(raw, &ruler, first).unwrap();
    world.propose_government_change(raw, minister, other.clone()).unwrap();
    let head = world.regime_government(raw).unwrap().motion.as_ref().unwrap();
    assert!(head.alternatives().all(|m| m.sponsor.is_some() && !m.voted(&ruler)));
    assert_eq!(head.alternatives().count(), 2);
    assert!(world.vote_government_change(raw, &ruler, true).is_err());
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    assert!(world.cast_constitution(&id,0,minister,Ballot::Veto).is_err());
    for (vote, index) in [(Ballot::Support,0), (Ballot::Oppose,1), (Ballot::Abstain,2),
        (Ballot::Neutral,3), (Ballot::Veto,4)] {
        world.cast_constitution(&id,0,&ruler,vote).unwrap();
        let tally = world.regime_government(raw).unwrap().motion.as_ref().unwrap().tally();
        assert_eq!(tally[index],1);
        assert_eq!(tally[..5].iter().sum::<u64>(), 1);
        if vote == Ballot::Support { assert!(world.cast_constitution(&id,1,&ruler,vote).is_err()); }
    }
    world.cast_constitution(&id,1,&ruler,Ballot::Support).unwrap();
    world.validate_governance().unwrap();
    world.clock.advance_minutes(4 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    let gov = world.regime_government(raw).unwrap();
    assert_eq!(gov.motion.as_ref().unwrap().proposal,other);
    assert!(gov.last_decision.iter().any(|line| line.contains("遭否决")));
    assert!(world.enact_government_change(raw,&ruler).is_err());
    assert!(world.vote_government_change(raw,&ruler,false).is_err());
    world.clock.advance_minutes(7 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    let gov = world.regime_government(raw).unwrap();
    assert_eq!(gov.records.len(),1);
    assert_eq!(gov.clauses().central, CentralDecision::ParliamentaryMajority);
    world.validate_governance().unwrap();
}

#[test]
fn parliamentary_vacancy_uses_confidence_without_inheriting_the_premiership() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::Succession;
    let b = WorldBootstrap::load().unwrap();
    let mut world = b.create("german_empire").unwrap();
    let uk = OrgId::new("organization:gov_british_isles_1900").unwrap();
    let raw = uk.as_str();
    let law = world.regime_government(raw).unwrap().clauses();
    assert_eq!(law.head, HeadOfState::Hereditary);
    assert_eq!(world.org_registry.live(&uk).unwrap().charter().succession, Succession::Election);
    let pm = "person:historical_salisbury";
    assert_eq!(world.government_cabinet(raw).unwrap().leader.as_deref(), Some(pm));
    let character = crate::formal_character::political_death(&world.player, &world.identities,
        world.character.day, &world.character, pm, "regression: parliamentary vacancy").unwrap();
    world.settle_person_death(pm, world.clock.snapshot().total_minutes).unwrap();
    world.character = character;
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert!(world.org_registry.office_is_acting(&uk));
    let interim = world.government_mandate(raw).unwrap();
    assert_eq!(interim.head_of_state, Some("person:historical_victoria"));
    assert!(interim.cabinet_chiefs.is_empty());
    let m = world.regime_government(raw).unwrap().motion.as_ref().unwrap();
    let GovernmentProposal::Transfer { path, incoming } = &m.proposal else { panic!() };
    assert_eq!(*path, PowerTransfer::NoConfidence);
    assert!(m.sponsor.is_some() && !m.carried());
    assert!(!m.electorate.contains(pm));
    let next = incoming.leader.clone().unwrap();
    let electorate = m.electorate.clone();
    world.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    for voter in electorate { world.vote_government_change(raw, &voter, true).unwrap(); }
    world.clock.advance_minutes(4 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert!(world.org_registry.office_is_acting(&uk));
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert_eq!(world.regime_government(raw).unwrap().clauses(), law);
    assert!(world.government_signatory(raw, &next));
    let installed = world.government_mandate(raw).unwrap();
    assert_eq!(installed.head_of_state, Some("person:historical_victoria"));
    assert_eq!(installed.cabinet_chiefs, [next.as_str()]);
    assert_eq!(installed.signatory, Some(next.as_str()));
    assert!(!world.org_registry.office_is_acting(&uk));
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn unstaffed_elective_government_convenes_without_fabricating_people() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::Principal;
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let count = world.named_people().count();
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    let (raw, motion) = world.regime.governance.0.iter().find_map(|(id, gov)| {
        let motion = gov.motion.as_ref()?;
        (motion.collective() && gov.clauses().head == HeadOfState::PeriodicallyElected)
            .then_some((id.clone(),motion))
    }).expect("opening contains unstaffed governments with no personal roll");
    assert!(motion.electorate.is_empty());
    assert_eq!(motion.proposer,raw);
    assert!(!motion.carried());
    let key = OrgId::new(&raw).unwrap();
    world.clock.advance_minutes(6 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert!(world.regime_government(&raw).unwrap().motion.as_ref().unwrap().carried());
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert!(matches!(world.org_registry.office_holder(&key),Some(Principal::Faction(_))));
    assert!(!world.org_registry.office_is_acting(&key));
    assert_eq!(world.named_people().count(),count);
    assert!(world.government_cabinet(&raw).unwrap().members().next().is_none());
    assert!(world.negotiating_officer(&raw).is_none());
    assert!(world.public_works_authorized(&raw, None));
    assert!(!world.public_works_authorized(&raw, Some(&raw)));
    assert!(!world.public_works_authorized(&raw, Some(&world.player)));
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

fn approve(world: &mut InitialWorld, government: &str, actor: &str, proposal: GovernmentProposal) {
    let delay = if matches!(proposal, GovernmentProposal::Amend(_)) { 13 } else { 7 };
    let before = world.regime_government(government).unwrap().records.len();
    world.propose_government_change(government, actor, proposal).unwrap();
    advance_days(world, 2);
    let voters = world.regime_government(government).unwrap().motion.as_ref().unwrap().electorate.clone();
    let threshold = voters.len() / 2 + 1;
    for voter in voters.into_iter().take(threshold) {
        world.vote_government_change(government, &voter, true).unwrap();
    }
    assert!(world.enact_government_change(government, actor).is_err());
    advance_days(world, delay - 2);
    assert_eq!(world.regime_government(government).unwrap().records.len(), before + 1);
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
    advance_days(&mut world, 2);
    world.vote_government_change(DE, &leader, true).unwrap();
    world.vote_government_change(DE, &voter, false).unwrap();
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    let motion = world.regime_government(DE).unwrap().motion.as_ref().unwrap();
    assert!(motion.rejections.contains(&voter));
    assert!(!motion.approvals.contains(&voter));
    assert!(motion.crisis_reference.is_none());
    world.vote_government_change(DE, &voter, true).unwrap();
    assert!(world.regime_government(DE).unwrap().motion.as_ref().unwrap().rejections.is_empty());
    assert!(world.enact_government_change(DE, &leader).is_err());
    advance_days(&mut world, 11);
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.regime_government(DE).unwrap().clauses().local, LocalGovernance::WorkersPeasantsSoldiers);
}

#[test]
fn authorized_cabinet_change_binds_and_automatically_exchanges_only_the_signature() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::formal_clock::MINUTES_PER_DAY;
    const DE: &str = "organization:gov_german_empire";
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let id = OrgId::new(DE).unwrap();
    let law = world.regime_government(DE).unwrap().clauses();
    let mut incoming = world.government_cabinet(DE).unwrap().clone();
    let prior = incoming.leader.take().unwrap();
    let successor = incoming.ministers.pop_first().unwrap();
    incoming.ministers.insert(prior.clone());
    incoming.leader = Some(successor.clone());
    world.propose_government_change(DE, &prior, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment, incoming: incoming.clone(),
    }).unwrap();
    assert!(world.vote_government_change(DE, &prior, false).is_err());
    assert!(world.constitution_summary(&id).iter().any(|s| s.contains("起草中")));
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.clock.advance_minutes(2 * MINUTES_PER_DAY).unwrap();
    world.vote_government_change(DE, &prior, true).unwrap();
    world.clock.advance_minutes(4 * MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert!(world.constitution_summary(&id).iter().any(|s| s.contains("已通过")));
    assert!(world.withdraw_government_change(DE, &prior).is_err());
    assert!(world.vote_government_change(DE, &prior, false).is_err());
    assert!(world.enact_government_change(DE, &prior).is_err());
    assert!(world.org_registry.office_held_by(&id, &prior));
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_constitutions().unwrap();
    assert_eq!(world.government_cabinet(DE), Some(&incoming));
    assert_eq!(world.regime_government(DE).unwrap().clauses(), law);
    assert!(world.regime_government(DE).unwrap().motion.is_none());
    assert!(world.org_registry.office_held_by(&id, &successor));
    assert!(!world.org_registry.office_held_by(&id, &prior));
    let roles = world.government_mandate(DE).unwrap();
    assert_eq!(roles.head_of_state, Some(prior.as_str()));
    assert_eq!(roles.cabinet_chiefs, [successor.as_str()]);
    assert_eq!(roles.signatory, Some(successor.as_str()));
    assert_eq!(world.hereditary_predecessor(DE), Some(prior.as_str()));
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}

#[test]
fn adopted_amendment_survives_the_last_minister_and_is_published_by_the_caretaker() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::formal_clock::MINUTES_PER_DAY;
    const DE: &str = "organization:gov_german_empire";
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    let id = OrgId::new(DE).unwrap();
    let leader = world.government_cabinet(DE).unwrap().leader.clone().unwrap();
    approve(&mut world, DE, &leader, GovernmentProposal::Transfer {
        path: PowerTransfer::RoyalAppointment,
        incoming: Cabinet { leader: Some(leader.clone()), ministers: BTreeSet::new() },
    });
    let article = Amendment::Central(CentralDecision::ParliamentaryMajority);
    world.propose_government_change(DE, &leader, GovernmentProposal::Amend(article)).unwrap();
    advance_days(&mut world, 2);
    world.vote_government_change(DE, &leader, true).unwrap();
    advance_days(&mut world, 4);
    assert!(world.regime_government(DE).unwrap().motion.as_ref().unwrap().carried());
    let character = crate::formal_character::political_death(&world.player, &world.identities,
        world.character.day, &world.character, &leader, "regression: minister vacancy").unwrap();
    world.settle_person_death(&leader, world.clock.snapshot().total_minutes).unwrap();
    world.character = character;
    assert!(world.government_cabinet(DE).unwrap().members().next().is_none());
    world.clock.advance_minutes(6 * MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert!(world.org_registry.office_is_acting(&id));
    assert!(world.regime_government(DE).unwrap().motion.is_some());
    assert!(world.enact_government_change(DE, DE).is_err());
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    let gov = world.regime_government(DE).unwrap();
    assert!(gov.motion.is_none());
    assert_eq!(gov.clauses().central, CentralDecision::ParliamentaryMajority);
    assert!(matches!(&gov.records.last().unwrap().action, GovernmentAction::Ratified {
        enacted_by, .. } if enacted_by == DE));
    world.validate_governance().unwrap();
    world.validate_offices().unwrap();
}
