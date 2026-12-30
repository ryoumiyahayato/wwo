use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_clock::MINUTES_PER_DAY;
use std::time::Instant;

#[test]
fn ballot_attendance_and_veto_are_distinct() {
    let mut tally = Tally::default();
    tally.count(Ballot::Support, 32);
    tally.count(Ballot::Oppose, 10);
    tally.count(Ballot::Neutral, 58);
    assert!(!tally.carried(false));
    tally.neutral -= 8;
    tally.count(Ballot::Abstain, 8);
    assert!(tally.carried(false));
    assert!(!tally.carried(true));
    tally.count(Ballot::Support, 104);
    assert!(tally.carried(true));
    tally.count(Ballot::Veto, 1);
    assert!(!tally.carried(false));
}

#[test]
fn secession_vote_binds_the_original_line_despite_next_day_recovery() -> io::Result<()> {
    use AffiliationAction::*;
    let b = WorldBootstrap::load()?;
    let mut w = b.create("empire_of_japan")?;
    let child = OrgId::new("organization:chilean_state_railways")?;
    let state = "organization:gov_chile_1900";
    let line = child.as_str();
    let seats = w.org_registry.live(&child)?.factions().len();
    let title = w.org_registry.live(&child)?.treasury().cloned();
    for slot in 0..seats {
        w.org_registry.set_discontent(&child, slot, Percent::new(80)?)?;
    }
    w.org_registry.set_parent_control(&child, Percent::new(49)?)?;
    let proposal = Measure::Affiliation { other: state.into(), action: Secede };
    let number = w.file_motion(&child, 0, proposal.clone())?;
    w.advance_migrated_domains((DRAFT_DAYS + REVIEW_DAYS) * MINUTES_PER_DAY, &BTreeMap::new())?;
    let motion = w.motion(&child, number)?;
    assert_eq!(motion.stage, Stage::Approved, "{motion:?}");
    assert_eq!(motion.basis, Power::Members);
    for slot in 0..seats { w.org_registry.set_discontent(&child, slot, Percent::new(0)?)?; }
    w.org_registry.set_parent_control(&child, Percent::new(75)?)?;
    assert!(w.check_affiliation_decision(line, state, Secede).is_err());
    assert!(w.apply_affiliation_decision(line, state, Secede).is_err());
    let saved = serde_json::from_value(w.snapshot())?;
    // A legally released and re-established line is a different mandate.
    w.apply_affiliation_decision(state, line, Release)?;
    w.apply_affiliation_decision(state, line, Establish)?;
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&child, number)?.stage, Stage::Failed);
    assert_eq!(w.org_registry.live(&child)?.parent().unwrap().as_str(), state);
    drop(w);
    let mut w = b.restore_native(saved)?;
    // The very same approval still binds the original relationship even
    // though a new application would fail at the present control level.
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&child, number)?.stage, Stage::Completed);
    assert_eq!(w.org_registry.live(&child)?.ended_affiliation(), Some(Secede));
    assert_eq!(w.org_registry.live(&child)?.treasury(), title.as_ref());
    assert!(w.org_registry.live(&child)?.parent().is_none());
    w.validate_affiliations()?;
    w.validate_councils()
}

#[test]
fn failed_competing_appointments_leave_a_majority_window_and_cannot_extend_a_term() -> io::Result<()> {
    use crate::org_core::OfficeCommand;
    let mut w = WorldBootstrap::load()?.create("german_empire")?;
    let id = OrgId::new("organization:opening_berlin_merchant")?;
    w.accept_organization_partnership(id.as_str())?;
    w.org_registry.amend(&id, Amendment::Succession(Succession::Appointment))?;
    let nominee = Principal::Faction(1);
    let proposal = Measure::Appoint(nominee.clone());
    let first = w.file_motion(&id, 0, proposal.clone())?;
    let rival = w.file_motion(&id, 1, Measure::Appoint(Principal::Faction(0)))?;
    assert_eq!(w.motion(&id, first)?.decide, w.motion(&id, rival)?.decide);
    w.clock.advance_minutes((DRAFT_DAYS + REVIEW_DAYS) * MINUTES_PER_DAY)?;
    w.advance_councils()?;
    assert_eq!(w.motion(&id, first)?.stage, Stage::Rejected);
    assert_eq!(w.motion(&id, rival)?.stage, Stage::Rejected);
    assert!(w.file_motion(&id, 0, proposal.clone()).is_err());
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    assert!(w.file_motion(&id, 1, proposal.clone()).is_err());
    assert!(w.office_options(&id).contains(&OfficeCommand::Appoint(nominee)));
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    assert!(w.proposal_schedule(&id, 0, &proposal).is_ok());
    w.org_registry.amend(&id, Amendment::Succession(Succession::Election))?;
    let due = w.org_registry.office(&id).unwrap().since_day + 1461;
    w.clock.advance_minutes((due - DRAFT_DAYS - REVIEW_DAYS - w.clock.current_day()) * MINUTES_PER_DAY)?;
    assert!(w.file_motion(&id, 0, proposal.clone()).is_err());
    // A pre-existing open ballot in a restored world cannot block renewal.
    let old = w.commit_motion(&id, 0, proposal, (due, Power::Capital));
    w.clock.advance_minutes(DRAFT_DAYS * MINUTES_PER_DAY)?;
    w.advance_councils()?;
    w.cast_organization_vote(&id, old, Principal::Person(w.player.clone()), Ballot::Support)?;
    w.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY)?;
    w.advance_offices()?;
    assert_eq!(w.org_registry.office(&id).unwrap().since_day, due);
    w.advance_councils()?;
    assert_eq!(w.motion(&id, old)?.stage, Stage::Rejected);
    w.validate_councils()
}

#[test]
fn designation_vacancy_uses_one_capital_decision_and_survives_reload() -> io::Result<()> {
    use crate::org_core::OfficeCommand;
    let b = WorldBootstrap::load()?;
    let mut w = b.create("german_empire")?;
    let id = OrgId::new("organization:opening_berlin_merchant")?;
    w.accept_organization_partnership(id.as_str())?;
    w.org_registry.amend(&id, Amendment::Succession(Succession::Designation))?;
    let vacancy_day = w.clock.current_day();
    let option = |slot| Measure::FillDesignation { nominee: Principal::Faction(slot), vacancy_day };
    let payer = Principal::Person(w.player.clone());
    let people = w.named_people().count();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Faction(1)))?;
    assert!(w.file_motion(&id, 0, option(0)).is_err());
    w.issue_office_command(&id, OfficeCommand::Resign)?;
    assert!(w.council_agenda(&id).contains(&option(0)));
    assert!(w.propose_organization_measure(&id, 0, option(0)).is_err());
    assert!(w.file_motion(&id, 0, Measure::Appoint(Principal::Faction(0))).is_err());
    let first = w.file_motion(&id, 0, option(0))?;
    assert!(w.file_motion(&id, 0, option(1)).is_err());
    let rival = w.file_motion(&id, 1, option(1))?;
    assert_eq!(w.motion(&id, first)?.basis, Power::Capital);
    assert_eq!(w.motion(&id, first)?.decide, w.motion(&id, rival)?.decide);
    w.advance_migrated_domains(DRAFT_DAYS * MINUTES_PER_DAY, &BTreeMap::new())?;
    w.cast_organization_vote(&id, first, payer.clone(), Ballot::Support)?;
    assert!(!w.may_cast_ballot(&id, rival, &payer, Ballot::Support));
    w.advance_migrated_domains(REVIEW_DAYS * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, first)?.stage, Stage::Approved);
    assert_eq!(w.motion(&id, rival)?.stage, Stage::Rejected);
    assert!(w.org_registry.office_is_acting(&id));
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = b.restore_native(saved)?;
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, first)?.stage, Stage::Completed);
    assert_eq!(w.org_registry.office_holder(&id), Some(Principal::Faction(0)));
    assert!(!w.org_registry.office_is_acting(&id));
    assert_eq!(w.constituency(&id, Power::Capital), vec![(payer, 10_000)]);
    assert_eq!(w.org_registry.live(&id)?.charter().succession, Succession::Designation);
    assert!(w.check_business(&id, &option(1)).is_err());
    assert_eq!(w.named_people().count(), people);
    w.validate_offices()?;
    w.validate_councils()
}

#[test]
fn command_caretaker_cannot_cast_the_appointment_vote_for_a_vacant_designation() -> io::Result<()> {
    use crate::org_core::OfficeCommand;
    let mut w = WorldBootstrap::load()?.create("german_empire")?;
    let id = OrgId::new("organization:opening_berlin_merchant")?;
    let founder = w.org_registry.office_person(&id).unwrap().to_owned();
    let actor = Principal::Person(founder.clone());
    w.accept_organization_partnership(id.as_str())?;
    w.org_registry.amend(&id, Amendment::Power(Power::Command))?;
    w.org_registry.amend(&id, Amendment::Succession(Succession::Designation))?;
    w.issue_office_command(&id, OfficeCommand::Delegate(actor.clone()))?;
    w.issue_office_command(&id, OfficeCommand::Resign)?;
    let day = w.org_registry.iter().position(|r| r.id() == &id).unwrap() as i64 % 28 + 1;
    w.clock.advance_minutes(day * MINUTES_PER_DAY)?;
    w.advance_offices()?;
    w.advance_councils()?;
    let motion = w.organization_motions(&id).iter().find(|m|
        matches!(m.measure, Measure::FillDesignation { .. })).expect("autonomous proposal");
    let n = motion.number;
    assert_eq!(motion.basis, Power::Command);
    assert_eq!(w.constituency(&id, Power::Command), vec![(actor.clone(), 1)]);
    assert!(!w.speaks_on_motion(&id, motion, &actor, &founder));
    w.clock.advance_minutes(DRAFT_DAYS * MINUTES_PER_DAY)?;
    w.advance_councils()?;
    assert!(w.check_stance(&id, n, &actor, Ballot::Support).is_err());
    assert!(w.check_stance(&id, n, &actor, Ballot::Veto).is_err());
    w.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY)?;
    w.advance_councils()?;
    assert_eq!(w.motion(&id, n)?.tally.support, 1);
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.advance_councils()?;
    assert_eq!(w.motion(&id, n)?.stage, Stage::Completed);
    assert!(matches!(w.org_registry.office_holder(&id), Some(Principal::Faction(_))));
    assert!(!w.org_registry.office_is_acting(&id));
    w.validate_councils()
}

#[test]
fn london_delegates_exchange_two_distinct_pledges_on_the_live_register() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let id = OrgId::new("organization:opening_london_association")?;
    w.join_local_association(id.as_str())?;
    w.support_faction(&id, Some(1))?;
    w.join_faction(&id, Some(1))?;
    let ours = Principal::Faction(1);
    let theirs = Principal::Faction(0);
    let mut offer = Negotiation { faction: 1, counterpart: ours.clone(), return_vote: None,
        request: Request::Sponsorship(Measure::OpenFund), days: 90, dues: 0 };
    let initial = w.assess_council_offer(&id, &offer)?;
    assert_eq!((initial.support_limit, initial.credited_days), (None, 90));
    w.settle_council_offer(&id, offer.clone())?;
    w.advance_migrated_domains(7 * MINUTES_PER_DAY, &BTreeMap::new())?;
    offer.request = Request::Representation;
    offer.dues = 5;
    let extension = w.assess_council_offer(&id, &offer)?;
    assert_eq!((extension.credited_days, extension.expires), (90, initial.expires + 90));
    w.settle_council_offer(&id, offer)?;
    let row = w.meeting_body(&id)?;
    // Ask for backing on the distinct succession article most acceptable
    // to the other bloc under this chamber's current conditions.
    let article = w.council_agenda(&id).into_iter()
        .filter(|m| matches!(m, Measure::Succession(_)) && w.proposal_schedule(&id, 1, m).is_ok())
        .max_by_key(|m| w.issue_preference(row, &theirs, m)).unwrap();
    let first = w.propose_organization_measure(&id, 1, article)?;
    let next = w.file_motion(&id, 0, Measure::Disclosure(75))?;
    let rival = w.propose_organization_measure(&id, 1, Measure::Disclosure(50))?;
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
    let mut deal = Negotiation { faction: 0, counterpart: theirs.clone(), days: 0, dues: 60,
        request: Request::Endorsement(first), return_vote: Some((next, ours.clone())) };
    let before = w.balance().unwrap().cash;
    let agreements = w.council_totals().agreements;
    assert!(w.reciprocal_choices(&id, &deal).contains(&(next, ours.clone())));
    for bad in [(next, theirs.clone()), (first, ours.clone())] {
        deal.return_vote = Some(bad);
        assert!(w.settle_council_offer(&id, deal.clone()).is_err());
        assert_eq!(w.balance().unwrap().cash, before);
        assert_eq!(w.council_totals().agreements, agreements);
    }
    deal.return_vote = Some((next, ours.clone()));
    let assessment = w.assess_council_offer(&id, &deal)?;
    assert!(assessment.accepted, "{:?}", assessment.reasons);
    w.settle_council_offer(&id, deal.clone())?;
    assert!(w.settle_council_offer(&id, deal).is_err());
    assert_eq!(w.balance().unwrap().cash, before - 60);
    assert_eq!(w.council_totals().agreements, agreements + 1);
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = b.restore_native(saved)?;
    assert_eq!(w.own_instruction(&id, next, &ours), Some((Ballot::Support, true)));
    assert!(!w.may_cast_ballot(&id, next, &ours, Ballot::Oppose));
    assert!(!w.may_cast_ballot(&id, rival, &ours, Ballot::Support));
    assert!(w.current_instructions(&id, first).iter().any(|s| s.principal == theirs && s.agreement));
    assert!(w.my_council_agreements(&id)[0].1.contains(&format!("第 {next} 号")));
    w.cast_organization_vote(&id, rival, ours.clone(), Ballot::Oppose)?;
    let actor = w.player.clone();
    let original = w.participation(&id, &actor);
    let mandate = w.returnable_faction_mandate(&id, 1).unwrap();
    let paid = w.balance().unwrap().cash;
    w.return_faction_mandate(&id, 1, mandate)?;
    assert_eq!(w.balance().unwrap().cash, paid);
    assert_eq!(w.council_totals().agreements, agreements + 1);
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = b.restore_native(saved)?;
    assert!(w.council_member(&id, &actor));
    assert_eq!(w.participation(&id, &actor), Participation { representative_until: 0, ..original });
    assert!(!w.represents_faction(&id, 1, &actor));
    assert!(!w.may_cast_ballot(&id, rival, &ours, Ballot::Oppose));
    assert!(!w.motion(&id, rival)?.stances.iter().any(|s| s.principal == ours));
    assert!(w.motion(&id, next)?.stances.iter().any(|s| s.principal == ours && s.agreement));
    assert!(w.my_council_agreements(&id).iter().any(|a| a.1.contains("代表授权已结束")));
    w.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, first)?.faction_votes[0], Some(Ballot::Support));
    assert_eq!(w.motion(&id, next)?.faction_votes[1], Some(Ballot::Support));
    assert_ne!(w.motion(&id, rival)?.faction_votes[1], Some(Ballot::Support));
    // Two grants within a single day have equal expiry but distinct receipts.
    let renewal = Negotiation { faction: 1, counterpart: ours, request: Request::Representation,
        days: 90, dues: 0, return_vote: None };
    w.settle_council_offer(&id, renewal.clone())?;
    let returned = w.returnable_faction_mandate(&id, 1).unwrap();
    w.return_faction_mandate(&id, 1, returned)?;
    w.settle_council_offer(&id, renewal)?;
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = b.restore_native(saved)?;
    let current = w.returnable_faction_mandate(&id, 1).unwrap();
    assert_eq!(current.0, returned.0);
    assert_ne!(current.1, returned.1);
    assert!(w.return_faction_mandate(&id, 1, returned).is_err());
    assert!(w.represents_faction(&id, 1, &actor));
    assert_eq!(w.my_council_agreements(&id).iter().filter(|a| a.1.contains("代表授权已结束")).count(), 2);
    w.validate_councils()
}

#[test]
fn london_member_must_negotiate_and_the_fund_settles_once() -> io::Result<()> {
    let data = WorldBootstrap::load()?;
    let mut w = data.create("british_isles_1900")?;
    let id = OrgId::new("organization:opening_london_association")?;
    let raw = id.as_str();
    let player = w.player.clone();
    let count = w.named_people().count();
    assert!(w.organization("organization:opening_rouen_merchant").is_some());
    assert!(!w.named_people().any(|p| p == "person:opening_rouen_merchant_manager"));
    assert!(!w.council_member(&id, &player));
    w.join_local_association(raw)?;
    assert!(w.council_member(&id, &player));
    assert!(!w.org_can_operate(raw, &player));
    assert!(w.issue_organization_order(&id, Measure::OpenFund).is_err());
    assert!(w.join_faction(&id, Some(1)).is_err());
    w.support_faction(&id, Some(1))?;
    assert_eq!(w.my_faction_standing(&id).as_deref(), Some("支持会员派"));
    w.join_faction(&id, Some(1))?;
    assert_eq!(w.my_faction_standing(&id).as_deref(), Some("会员派 · 成员"));
    assert!(!w.represents_faction(&id, 1, &player));
    assert!(w.propose_organization_measure(&id, 1, Measure::OpenFund).is_err());
    let mut offer = Negotiation { counterpart: Principal::Faction(1), faction: 1, return_vote: None,
        days: 90, dues: 0, request: Request::Sponsorship(Measure::OpenFund) };
    let mut low = offer.clone();
    low.days = 14;
    if !w.assess_council_offer(&id, &low)?.accepted {
        let replies = w.counteroffers(&id, &low);
        assert!(replies.iter().any(|r| r.days > 14 && r.dues == 0));
        assert!(w.my_council_agreements(&id).is_empty());
        assert!(w.settle_council_offer(&id, low).is_err());
        assert_eq!(w.participation(&id, &player).pledged_until, 0);
    }
    w.settle_council_offer(&id, offer.clone())?;
    let n = w.organization_motions(&id)[0].number;
    assert_eq!(w.my_council_agreements(&id)[0].2, Some(n));
    assert!(w.settle_council_offer(&id, offer.clone()).is_err());
    assert!(w.leave_local_association(raw).is_err());
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, n)?.stage, Stage::Review);
    assert_ne!(w.next_council_business(&id).unwrap().0, 0);
    assert!(w.cast_organization_vote(&id, n, Principal::Faction(1), Ballot::Support).is_err());
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = data.restore_native(saved)?;
    assert_eq!(w.motion(&id, n)?.stage, Stage::Review);
    w.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, n)?.stage, Stage::Approved);
    let agreements = w.council_totals().agreements;
    let until = w.participation(&id, &player).pledged_until;
    let expired = Negotiation { request: Request::Sponsorship(Measure::Revoke(n)), ..offer.clone() };
    assert!(w.settle_council_offer(&id, expired).is_err());
    assert_eq!(w.participation(&id, &player).pledged_until, until);
    assert_eq!(w.council_totals().agreements, agreements);
    assert_eq!(w.motion(&id, n)?.faction_votes[..2], [Some(Ballot::Support); 2]);
    assert_eq!(w.faction_trust(&id, 0, 1), 0);
    assert!(w.organization_fund(raw).is_none());
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, n)?.stage, Stage::Completed);
    assert_eq!((w.faction_trust(&id, 0, 1), w.faction_trust(&id, 1, 0)), (2, 1));
    assert_eq!(w.organization_fund(raw).unwrap().cash, 0);
    let before = w.balance().unwrap().cash;
    offer.request = Request::Representation;
    offer.dues = 5;
    w.settle_council_offer(&id, offer.clone())?;
    assert!(w.settle_council_offer(&id, offer).is_err());
    assert_eq!(w.balance().unwrap().cash, before - 5);
    assert_eq!(w.organization_fund(raw).unwrap().cash, 5);
    let statement = w.council_statement(&id)?;
    assert_eq!(statement.balance, Some((5, 0, 5)));
    assert_eq!(statement.groups["议事协议"].received, 5);
    assert_eq!(statement.total.paid, 0);
    let agreements = w.my_council_agreements(&id);
    assert_eq!(agreements.len(), 2);
    assert!(agreements[0].1.contains("已缴"));
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = data.restore_native(saved)?;
    assert_eq!(w.my_council_agreements(&id), agreements);
    assert_eq!(w.council_statement(&id)?, statement);
    assert_eq!(w.organization_fund(raw).unwrap().cash, 5);
    assert!(w.represents_faction(&id, 1, &player));
    assert!(w.character_for_player().social.relationships.unwrap_or_default().iter()
        .any(|s| s.ends_with("会员派 · 代表")));
    assert!(w.faction_chair(&id, 1) != Some(player.as_str()));
    assert!(!w.org_can_operate(raw, &player));
    let mut articles = w.council_agenda(&id).into_iter().filter(|m| matches!(m, Measure::Disclosure(_)));
    let chosen = w.propose_organization_measure(&id, 1, articles.next().unwrap())?;
    let alternative = w.file_motion(&id, 0, articles.next().unwrap())?;
    assert_eq!(w.motion(&id, chosen)?.decide, w.motion(&id, alternative)?.decide);
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
    let voter = Principal::Faction(1);
    assert_eq!(w.next_council_business(&id), Some((0, w.motion(&id, chosen)?.decide, "可表决")));
    assert_eq!(w.own_instruction(&id, chosen, &voter), None);
    assert_eq!(w.own_ballot_preview(&id, chosen, &voter), Some(Ballot::Support));
    assert_ne!(w.own_ballot_preview(&id, alternative, &voter), Some(Ballot::Support));
    assert_eq!(w.own_ballot_preview(&id, chosen, &Principal::Faction(0)), None);
    w.cast_organization_vote(&id, chosen, voter.clone(), Ballot::Neutral)?;
    assert_eq!(w.own_instruction(&id, chosen, &voter), Some((Ballot::Neutral, false)));
    assert_eq!(w.own_ballot_preview(&id, chosen, &voter), Some(Ballot::Neutral));
    assert!(w.cast_organization_vote(&id, chosen, voter.clone(), Ballot::Veto).is_err());
    w.cast_organization_vote(&id, chosen, voter.clone(), Ballot::Support)?;
    assert!(!w.may_cast_ballot(&id, alternative, &voter, Ballot::Support));
    assert!(w.may_cast_ballot(&id, alternative, &voter, Ballot::Abstain));
    assert!(w.cast_organization_vote(&id, alternative, voter, Ballot::Support).is_err());
    w.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert!([chosen, alternative].into_iter().filter(|n| w.motion(&id, *n).unwrap().stage.binding()).count() <= 1);
    let totals = w.council_totals();
    w.advance_councils()?;
    assert_eq!(w.council_totals(), totals);
    assert_eq!(w.faction_trust(&id, 0, 1), 2);
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let mut w = data.restore_native(saved)?;
    assert_eq!(w.faction_trust(&id, 0, 1), 2);
    assert!(w.named_people().count() <= count);
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
    println!("London day {}   player agreements {}   fund {}   decision {:?} / {:?}   cash delta {}",
        w.clock.current_day(), totals.agreements, w.organization_fund(raw).unwrap().cash,
        w.motion(&id, chosen)?.tally, w.motion(&id, alternative)?.tally, actual - authorized);

    // The representative now has the floor alone. When the other faction
    // moves to repeal after one day, its vote falls on publication day.
    let current = w.org_registry.live(&id)?.charter().openness;
    assert_eq!(current.get(), 100);
    let article = w.propose_organization_measure(&id, 1, Measure::Disclosure(75))?;
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
    w.cast_organization_vote(&id, article, Principal::Faction(1), Ballot::Support)?;
    w.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, article)?.stage, Stage::Approved);
    assert!(w.propose_organization_measure(&id, 1, Measure::Disclosure(50)).is_err());
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    let repeal = w.file_motion(&id, 0, Measure::Revoke(article))?;
    assert!(w.requires_supermajority(&id, &w.motion(&id, repeal)?.measure));
    assert_eq!(w.motion(&id, article)?.decide + 7, w.motion(&id, repeal)?.decide);
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())?;
    w.cast_organization_vote(&id, repeal, Principal::Faction(1), Ballot::Support)?;
    w.advance_migrated_domains(4 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, repeal)?.stage, Stage::Completed);
    assert_eq!(w.motion(&id, article)?.stage, Stage::Revoked);
    assert_eq!(w.org_registry.live(&id)?.charter().openness, current);
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
    println!("London day {}   repeal {:?}   publication cancelled   openness {}   cash delta {}",
        w.clock.current_day(), w.motion(&id, repeal)?.tally, current.get(), actual - authorized);
    w.validate_councils()?;
    Ok(())
}

#[test]
fn elected_assessments_hold_separate_readings_and_execute_once_after_restore() -> io::Result<()> {
    use crate::formal_bootstrap::finance::TaxRates;
    let data = WorldBootstrap::load()?;
    let mut w = data.create("empire_of_japan")?;
    let id = w.org_registry.iter().find(|row| row.kind() == Kind::CentralGovernment
        && w.elected_revenue(row.id()) == Some(true) && !w.constituency(row.id(), Power::Members).is_empty())
        .expect("opening with elected public finances").id().clone();
    let raw = id.as_str();
    let prior = w.statutory_rates(raw).unwrap();
    let next = TaxRates { domestic_bp: prior.domestic_bp - 3, import_bp: prior.import_bp - 100 };
    w.refer_budget_rates(raw, next)?;
    w.refer_budget_rates(raw, next)?;
    let drafts: Vec<_> = w.organization_motions(&id).iter()
        .filter(|m| matches!(m.measure, Measure::Levy { .. })).cloned().collect();
    assert_eq!(drafts.len(), 2);
    assert_ne!(drafts[0].measure.subject(), drafts[1].measure.subject());
    for m in &drafts {
        assert_eq!(m.basis, Power::Members);
        assert!(!w.may_order(&id, &m.measure));
        assert!(w.issue_organization_order(&id, m.measure.clone()).is_err());
    }
    assert_eq!(w.statutory_rates(raw), Some(prior));
    w.advance_migrated_domains(6 * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.statutory_rates(raw), Some(prior));
    let mut approved = 0;
    let mut expected = prior;
    for d in &drafts {
        let result = w.motion(&id, d.number)?;
        println!("{} {:?} {:?} {:?} {}", raw, result.measure, result.stage, result.tally, result.note);
        assert!(matches!(result.stage, Stage::Approved | Stage::Rejected));
        if result.stage == Stage::Approved {
            approved += 1;
            let Measure::Levy { axis, after, .. } = result.measure else { unreachable!() };
            axis.write(&mut expected, after);
            assert!(w.file_motion(&id, 0, d.measure.clone()).is_err());
        }
    }
    assert!(approved > 0);
    let mut w = data.restore_native(serde_json::from_value(w.snapshot())?)?;
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.statutory_rates(raw), Some(expected));
    let counters = w.council_totals();
    w.advance_councils()?;
    assert_eq!(w.council_totals().completed, counters.completed);
    for d in &drafts {
        assert!(matches!(w.motion(&id, d.number)?.stage, Stage::Completed | Stage::Rejected));
    }
    Ok(())
}

#[test]
fn organizations_run_without_opening_the_desk_across_commercial_periods() -> io::Result<()> {
    use crate::formal_bootstrap::step::day_measurement;
    use crate::formal_bootstrap::allocation::AllocationPhase;
    let data = WorldBootstrap::load()?;
    let start = Instant::now();
    let opening = std::env::var("WWO_ORG_OPENING").ok();
    let polity = opening.as_deref().unwrap_or("empire_of_japan");
    let mut w = if opening.is_some() { data.create_sovereign(polity)? } else { data.create(polity)? };
    let madrid = OrgId::new("organization:gov_kingdom_of_spain")?;
    println!("opening government {polity}  Madrid signer {:?}", w.org_registry.office_person(&madrid));
    let mut last_signer = w.org_registry.office_person(&madrid).map(str::to_owned);
    let original = w.named_people().count();
    let check_sites = |world: &InitialWorld| -> io::Result<usize> {
        let mut firms = BTreeSet::new();
        for (plant, _) in world.industrial_plants() {
            let id = OrgId::new(plant.organization())?;
            let row = world.org_registry.get(&id)?;
            assert_eq!(row.kind(), Kind::Enterprise);
            if world.removed_factory(id.as_str()) || row.status() == Status::Closed {
                assert!(!world.convened(row), "closed site {}", id.as_str());
                assert!(world.clock.current_day() > 0);
                continue;
            }
            assert!(world.convened(row), "{}", id.as_str());
            assert!(world.org_registry.office_registered(&id), "{}", id.as_str());
            assert!(firms.insert(plant.firm()));
            assert_eq!(row.account_balance(&world.ledger)?.account_id, plant.account());
        }
        Ok(firms.len())
    };
    let sites = check_sites(&w)?;
    let mut groups = BTreeMap::new();
    for row in w.org_registry.iter().filter(|r| w.convened(r)) {
        *groups.entry(format!("{:?}", row.kind())).or_insert(0usize) += 1;
    }
    println!("opening {:?}  live {:?}  people {}  industrial firms {sites}", start.elapsed(), groups, original);
    let mut timings = Vec::new();
    let mut phases = Vec::new();
    let mut window_start = 1i64;
    let mut elapsed_us = 0u128;
    let mut segments = [0u128; 5];
    let mut organization_us = [0u128; 4];
    let mut arrivals = 0usize;
    let mut market_trades = 0usize;
    #[cfg(feature = "baseline-profile")]
    let mut extra_us = [0u128; 7];
    let mut alternatives = 0;
    let mut observed = 0;
    let mut waiting_since = BTreeMap::new();
    let mut previous_offices = w.org_registry.iter().filter(|r| w.convened(r))
        .map(|r| (r.id().clone(), w.org_registry.office_holder(r.id()))).collect::<BTreeMap<_,_>>();
    // Retain just the preceding observation. The estate has already settled
    // by the time a death appears in the next weekly report.
    let livelihoods = |world: &InitialWorld| world.named_people().map(|p| {
        let available = |id: &str| world.ledger.default_account(id).map(|a| a.available);
        let cabinet = world.regime_office_for(p).map(|id| {
            let retail = world.market_unit_for_person(p).zip(world.current_place(p)).and_then(|(unit, place)| {
                let center = world.stock_center(unit, place);
                crate::formal_livelihood::MEAL_GOODS.iter().filter_map(|&g| {
                    let quote = world.retail_quote_at(unit, &center, g, world.staple_weight_target()).ok()?;
                    Some((quote.amount_centimes, g, quote.unit_centimes))
                }).min()
            });
            (id.to_owned(), world.government_title(id, p), available(id), world.official_food_allowance(p), retail)
        });
        let job = world.work.contract(&world.work_opening, p).map(|j| (j.id.clone(), j.employer.clone(),
            available(&j.employer), world.work.booking(p), world.wages.oldest_unpaid_day(p, &j.employer)));
        let wage = world.ledger.personal_receipts(p).find(|r| r.incoming && r.kind == "wage")
            .map(|r| (r.minute / MINUTES_PER_DAY, r.id.to_owned(), r.amount));
        let food = world.person_livelihood(p).and_then(|life| life.last_day)
            .map(|l| (l.food_shortfall, l.consecutive_shortfall_days));
        (p.to_owned(), (cabinet, job, available(p), wage, food))
    }).collect::<BTreeMap<_,_>>();
    let mut prior_livelihoods = livelihoods(&w);
    // Keep the latest amount per invoice as work moves from claims to
    // evidence and then leaves the receipt window.
    let mut observed_shifts = BTreeMap::<String, i64>::new();
    let mut payroll_by_worker = BTreeMap::<String, (i64, i64, i64)>::new();
    let mut changed_offices = 0;
    let duration = std::env::var("WWO_ORG_DAYS").ok()
        .and_then(|d| d.parse::<i64>().ok()).unwrap_or(56).max(56);
    w.start_ration_observation();
    drop(w.macro_economy.take_relief_exits());
    // Original government purchase, not a replacement carriage ticket. Keep
    // the lot, food, kg and original stores after the receipt window expires.
    let mut relief_loads = BTreeMap::<String, (String, i64, String)>::new();
    let mut relief_closures = BTreeMap::<String, (&'static str, i64)>::new();
    let mut physical_exits = BTreeMap::new();
    let mut return_stock = BTreeMap::new();
    let mut relief_receipts = BTreeSet::new();
    let mut landed = 0.;
    let mut arrival_gross = 0.;
    let mut transit_loss = BTreeMap::<String, f64>::new();
    let mut issued = 0usize;
    #[derive(Default)]
    struct FactoryPeriod {
        applications: u64,
        idle: u64,
        unplaced: u64,
        last_stop: Option<String>,
        last_application: String,
        watches: u64,
        hours: u64,
        accrued: i128,
        received: i128,
        older: i128,
        last_site: String,
    }
    let mut industrial_people=BTreeMap::<String,FactoryPeriod>::new();
    #[derive(Default)]
    struct SitePeriod {
        days: u32,
        produced: u32,
        stops: BTreeMap<String, u32>,
        unattended: u32,
        last_gap: Option<String>,
    }
    let mut prior_applicants = BTreeMap::<String, BTreeSet<String>>::new();
    let mut site_periods = BTreeMap::<String, SitePeriod>::new();
    // Only actual factory workers. Stop personal cash at death even if
    // a later settlement of an old claim passes through the estate.
    let mut factory_lifetime=BTreeMap::<String,(u64,i128,i128)>::new();
    let mut industrial_sites=BTreeSet::new();
    let mut industrial_due=BTreeMap::<String,i128>::new();
    // Only troop bookings still present at a daily close can be identified
    // as reinforcements. A closed ticket alone cannot prove enlistment.
    let mut troop_tickets = BTreeMap::<u64, u64>::new();
    let (mut troop_paid_seats, mut troop_fares, mut troop_refunds, mut troop_refund_seats, mut troop_other_closed) =
        (0u64, 0i128, 0i128, 0u64, 0u64);
    let (mut watches,mut worked,mut no_pay,mut missing)=(0u64,0u64,0u64,0u64);
    let (mut same_day,mut later,mut accrued)=(0_i128,0_i128,0_i128);
    for day in 1..=duration {
        // Capture actual reservations before closing consumes them. Neither
        // an active line nor yesterday's hiring decision proves attendance.
        let applications = w.work.industrial.iter().map(|(who,b)| (who.clone(), b.site.clone()))
            .collect::<Vec<_>>();
        for (who, site) in &applications {
            prior_applicants.entry(site.clone()).or_default().insert(who.clone());
        }
        // Save only pre-close evidence for previously requested sites without a
        // booking. Today's close replaces the order, staffing and stop records.
        let mut gaps = BTreeMap::new();
        let mut crisis = None;
        for (site, people) in &prior_applicants {
            if applications.iter().any(|(_, s)| s == site) { continue; }
            let Some(key) = site.strip_prefix("site:") else { continue };
            let firm = format!("firm:{key}");
            let plant = w.enterprises.lines.get(&firm).map(|line| &line.plant)
                .or_else(|| w.enterprise_opening.industry.get(&firm))
                .or_else(|| w.enterprises.workshops.get(&firm).map(|shop| &shop.plant))
                .or_else(|| w.enterprises.construction.plant(&firm));
            let Some(plant) = plant else { continue };
            let watch = w.industrial_watch(plant);
            let signal = w.industrial_shift_principal(plant).and_then(|(operator, _)|
                w.industrial_recruitment(plant, &operator, day,
                    crisis.get_or_insert_with(|| w.dynamic_crises.industry_effects(day))));
            let mut reasons = BTreeMap::new();
            for person in people {
                let reason = if w.population.unit_for_person(person).is_none() { "absent/dead" }
                    else if !w.eligible_for_civil_work(person) { "ineligible" }
                    else if w.work.contract_booking(person).is_some() { "contract shift" }
                    else if w.work.booking(person).is_some() { "other booking" }
                    else if w.work.contract(&w.work_opening, person).is_some_and(|job| w.merchant_needs_worker(&job.employer)) { "pending retail" }
                    else if w.work.has_contract(person) { "other contract" }
                    else { "no contract" };
                *reasons.entry(reason).or_insert(0usize) += 1;
            }
            gaps.insert(site.as_str(), (plant.shift_hours(), plant.ordinary_posts(), watch, signal, reasons));
        }
        // Snapshot at the annual rotation and four-year election boundaries,
        // including 1460 (rotation) and 1461 (election) as distinct dates.
        let mut terms = Vec::new();
        if matches!(day % 365, 0 | 1 | 364) || matches!(day % 1461, 0 | 1 | 1460) {
            for row in w.org_registry.iter().filter(|r| !r.kind().is_government() && w.convened(r)) {
                let (law, length) = match row.charter().succession {
                    Succession::Election => ("election", 1461),
                    Succession::Rotation => ("rotation", 365),
                    _ => continue,
                };
                let Some(seat) = w.org_registry.office(row.id()) else { continue };
                if (day - seat.since_day - length).abs() <= 1 {
                    terms.push((row.id().clone(), law, seat.since_day + length, seat.since_day,
                        seat.incumbent.clone(), w.org_registry.office_holder(row.id()), seat.is_acting()));
                }
            }
        }
        day_measurement::enable();
        let step = Instant::now();
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        let elapsed = step.elapsed();
        for site in prior_applicants.keys() {
            let Some(key) = site.strip_prefix("site:") else { continue };
            let firm = format!("firm:{key}");
            let period = site_periods.entry(site.clone()).or_default();
            period.days += 1;
            if w.enterprises.industry_daily_batches.get(&firm).is_some_and(|&n| n > 0) {
                period.produced += 1;
                if !applications.iter().any(|(_, s)| s == site) {
                    period.unattended += 1;
                    period.last_gap = Some(format!("day {day} {:?}", gaps.get(site.as_str())));
                }
            } else {
                let reason = w.stopped_plant_attributions().get(&firm).filter(|s| s.day == day)
                    .map_or_else(|| "no record".to_owned(), |s| format!("{:?}", s.reason));
                *period.stops.entry(reason).or_default() += 1;
            }
        }
        let mut turnover = BTreeMap::new();
        let mut examples = BTreeMap::new();
        for (id, law, due, since, incumbent, holder, acting) in terms {
            let seat = w.org_registry.office(&id);
            let now = w.org_registry.office_holder(&id);
            let start = seat.map(|s| s.since_day);
            let result = match seat {
                None => "unavailable",
                Some(s) if s.is_acting() => "acting",
                Some(s) if s.incumbent.is_none() => "vacant",
                Some(s) if s.incumbent != incumbent => "new incumbent",
                Some(s) if s.since_day != since && day >= due => "renewed",
                Some(s) if s.since_day != since => "early reset",
                _ => "unchanged",
            };
            *turnover.entry((law, due, result, start.map(|d| d != since), now != holder)).or_insert(0usize) += 1;
            examples.entry((law, result)).or_insert_with(||
                format!("{} since {since}->{start:?} holder {holder:?}->{now:?} was acting {acting}", id.as_str()));
        }
        if !turnover.is_empty() {
            println!("day {day} office (law,due,result,since changed,holder changed) {turnover:?} examples {examples:?}");
        }
        timings.push(elapsed.as_millis());
        elapsed_us += elapsed.as_micros();
        let organization = day_measurement::take_organization();
        phases.push(organization);
        for (sum, us) in organization_us.iter_mut().zip(organization) { *sum += us; }
        for (sum, us) in segments.iter_mut().zip(day_measurement::take()) { *sum += us; }
        #[cfg(feature = "baseline-profile")]
        for (sum, us) in extra_us.iter_mut().zip(day_measurement::take_extra()) { *sum += us; }
        arrivals += w.macro_economy.last_arrivals().len();
        // A site can close before roll call. The last attendance receipt
        // still identifies that day's work. A former worker can also receive
        // an arrears payment after leaving the seven-day history.
        let boundary=w.clock.snapshot().total_minutes;
        let mut booked=BTreeMap::new();
        let staff=w.work.factory_staff.iter().chain(w.work.factory_history.iter()
            .filter_map(|(who,rows)|rows.last().map(|b|(who,b))));
        for (who,b) in staff {
            if b.end!=boundary || b.center.is_none() || booked.contains_key(who.as_str()) {continue;}
            let Some(pay)=b.center.as_ref().and_then(|c|w.macro_economy.local.get(c))
                .and_then(|m|m.factory_worker_pay(who,&b.site,b.end)) else {missing+=1;continue};
            industrial_sites.insert(b.site.clone());
            watches+=1;
            worked+=u64::from(pay.hours);
            let due=i128::from(pay.private_paid)+i128::from(pay.ordinary_due);
            no_pay+=u64::from(due==0);
            accrued+=due;
            let period=industrial_people.entry(who.clone()).or_default();
            period.watches+=1;
            period.hours+=u64::from(pay.hours);
            period.accrued+=due;
            period.last_site.clone_from(&b.site);
            let lifetime=factory_lifetime.entry(who.clone()).or_default();
            lifetime.0+=u64::from(pay.hours);
            lifetime.1+=due;
            *industrial_due.entry(who.clone()).or_default()+=due;
            booked.insert(who.as_str(),i128::from(pay.private_paid)+i128::from(pay.ordinary_paid));
        }
        for (who,site) in applications {
            let period = industrial_people.entry(who.clone()).or_default();
            period.applications += 1;
            if !booked.contains_key(who.as_str()) {
                let stop = site.strip_prefix("site:").and_then(|key|
                    w.stopped_plant_attributions().get(&format!("firm:{key}"))).filter(|s| s.day == day);
                if let Some(stop) = stop {
                    period.idle += 1;
                    period.last_stop = Some(format!("{site}/{:?}", stop.reason));
                } else {
                    period.unplaced += 1;
                }
            }
            period.last_application = site;
        }
        industrial_due.retain(|who,debt| {
            let received=w.ledger.personal_receipts(who).take_while(|r|r.minute==boundary)
                .filter(|r|r.incoming && r.id.contains(":worker:account:personal:")
                    && (r.kind=="wage" && r.id.starts_with("private-wage:")
                        || r.kind=="producer_receipts" && (r.id.starts_with("producer-payout:")
                            || r.id.starts_with("retail-income:"))))
                .map(|r|i128::from(r.amount)).sum::<i128>();
            let current=booked.get(who.as_str()).copied().unwrap_or(0);
            if received<current || received>*debt {missing+=1;}
            same_day+=current.min(received);
            later+=(received-current).max(0);
            if received>0 {
                let period=industrial_people.entry(who.clone()).or_default();
                period.received+=received;
                period.older+=(received-current).max(0);
                if w.character.system.death(who).is_none_or(|d| i64::from(d.day)>=day) {
                    factory_lifetime.entry(who.clone()).or_default().2+=received;
                }
            }
            *debt-=received;
            *debt!=0
        });
        if day%28==0 || day==duration {
            println!("day {day} industrial workers {} sites {} shifts {watches} hours {worked} accrued {accrued} paid on shift {same_day} older receipts {later} outstanding {} zero entitlement {no_pay} unmatched {missing}",
                industrial_people.values().filter(|p| p.watches>0).count(),industrial_sites.len(),industrial_due.values().sum::<i128>());
            for (who,p) in &industrial_people {
                let site=if p.watches>0 {p.last_site.as_str()} else {"none"};
                let unpaid=industrial_due.get(who).copied().unwrap_or_default();
                println!("day {day} industrial {who} last site {site} shifts {} hours {} accrued {} received {} incl older {} outstanding {unpaid} applications {} last {} stopped {} {:?} other unplaced {}",
                    p.watches,p.hours,p.accrued,p.received,p.older,p.applications,p.last_application,p.idle,p.last_stop,p.unplaced);
            }
            industrial_people.clear();
            for (site, p) in std::mem::take(&mut site_periods) {
                println!("day {day} watched {site} days {} produced {} stops {:?} produced without booking {} last (hours,posts,watch,signal,prior applicants) {:?}",
                    p.days, p.produced, p.stops, p.unattended, p.last_gap);
            }
            industrial_sites.clear();
            (watches,worked,no_pay,missing)=(0,0,0,0);
            (same_day,later,accrued)=(0,0,0);
        }
        // Newest first. Include both boundaries and deduplicate midnight
        // postings by shipment ID. A same-day write-off may leave no open row.
        for owner in w.ledger.treasuries() {
            for r in w.ledger.personal_receipts(owner).take_while(|r| r.minute >= (day-1)*MINUTES_PER_DAY) {
                if !r.reference.starts_with("formal_shipment:") { continue; }
                if r.incoming {
                    let reason = match r.kind {
                        "cargo_refund" if r.id.starts_with("return:") => "returned",
                        "marine_claim" if r.id.starts_with("marine-claim:") => "marine",
                        "goods" if r.id.starts_with("salvage:") => "salvaged",
                        _ => continue,
                    };
                    relief_closures.insert(r.reference.to_owned(), (reason, r.amount));
                } else if r.kind == "goods" && !relief_loads.contains_key(r.reference) {
                    // ReliefContract::receipt stores [milli,ticks,cap,commodity,...].
                    let Some((_, terms)) = r.id.split_once(":relief:")
                        .and_then(|(_, tail)| tail.split_once(':')) else { continue };
                    let terms = serde_json::from_str::<serde_json::Value>(terms).unwrap_or_default();
                    if let (Some(kg), Some(good)) = (terms[0].as_i64(), terms[3].as_str()) {
                        relief_loads.insert(r.reference.to_owned(), (good.to_owned(), kg, terms[4].to_string()));
                    } else {
                        println!("day {day} public relief unreadable invoice {}", r.reference);
                    }
                }
            }
        }
        for (id, reason, net) in w.macro_economy.take_relief_exits() {
            if reason == "custody" {
                if return_stock.insert(id.clone(), net).is_some() {
                    println!("day {day} duplicate public relief custody {id}");
                }
                continue;
            }
            println!("day {day} public relief closed {id} {reason} treasury receipt {:?}", relief_closures.get(&id));
            if physical_exits.insert(id.clone(), (reason, net)).is_some() {
                println!("day {day} public relief duplicate physical exit {id}");
            }
        }
        let mut record_relief = |s: &crate::formal_macro::Shipment, retained: bool| {
            if matches!(s.settlement(),crate::formal_macro::SettlementMode::Relief(_))
                && s.carriage.as_ref().is_some_and(|c| !c.returning) && relief_receipts.insert(s.id.clone()) {
                let net = s.received_units();
                if retained {
                    println!("day {day} public relief found only in retained arrivals {} {} hour {} gross/net kg {:.3}/{:.6}",
                        s.id, s.commodity, s.arrival_hour, s.units*1000., net*1000.);
                }
                landed += net;
                arrival_gross += s.units;
                if net < s.units {
                    *transit_loss.entry(s.commodity.clone()).or_default() += (s.units-net)*1000.;
                }
                if !relief_loads.contains_key(&s.id) {
                    println!("day {day} public relief arrival without observed invoice {} {} {} kg",
                        s.id, s.commodity, s.units*1000.);
                }
            }
        };
        for s in w.macro_economy.last_arrivals() { record_relief(s, false); }
        issued += w.macro_economy.local.values().filter_map(|n|n.public_meals.as_ref())
            .filter(|b|b.day==day as u32).map(|b|b.issued.len()).sum::<usize>();
        assert_eq!(w.clock.current_day(), day);
        let mut current_tickets = BTreeMap::new();
        for ticket in w.troop_reservation_ids() {
            let Some(plan) = w.transport.plan(ticket) else { continue };
            let seats = u64::from(plan.load_units());
            if troop_tickets.remove(&ticket).is_none() {
                if let Some(payment) = w.ledger.payment(&format!("transport:fare:{ticket}")) {
                    troop_paid_seats += seats;
                    troop_fares += i128::from(payment.amount);
                }
            }
            current_tickets.insert(ticket, seats);
        }
        for (ticket, seats) in troop_tickets {
            if let Some(payment) = w.ledger.payment(&format!("transport:refund:{ticket}")) {
                troop_refunds += i128::from(payment.amount);
                troop_refund_seats += seats;
            } else {
                troop_other_closed += seats;
            }
        }
        troop_tickets = current_tickets;
        let signer = w.org_registry.office_person(&madrid);
        if signer != last_signer.as_deref() || day == 865 || day == 866 {
            println!("day {day}   Madrid signer {signer:?}   office {:?}", w.org_registry.office(&madrid));
            last_signer = signer.map(str::to_owned);
        }
        let (actual, authorized) = w.ledger.cash_conservation();
        assert_eq!(actual, authorized, "day {day}");
        if day % 7 == 0 || day == 1 || day == duration {
            observed_shifts = w.wages.observed_shifts().map(|(id, person, hours, due, paid)| {
                let total = payroll_by_worker.entry(person.to_owned()).or_default();
                if let Some(previous) = observed_shifts.get(id) {
                    total.2 += paid - *previous;
                } else {
                    total.0 += hours;
                    total.1 += due;
                    total.2 += paid;
                }
                (id.to_owned(), paid)
            }).collect();
            // The recourse window covers seven days. Include only receipts
            // since the previous observation, excluding retained old disputes.
            for shipment in w.macro_economy.settled_cargo().iter().chain(w.macro_economy.last_arrivals()) {
                if shipment.arrival_hour > observed * 24 { record_relief(shipment, true); }
                if shipment.arrival_hour > observed * 24 && shipment.arrival_hour <= day * 24
                    && matches!(shipment.settlement(), crate::formal_macro::SettlementMode::OpenMarket)
                {
                    market_trades += 1;
                }
            }
            let previous_signers = previous_offices.values().filter_map(|holder| match holder {
                Some(Principal::Person(p)) => Some(p.as_str()),
                _ => None,
            }).collect::<BTreeSet<_>>();
            let mut deaths = BTreeMap::new();
            let mut shortages = BTreeMap::new();
            let mut empty_shelves = BTreeMap::new();
            let mut short_centers = BTreeSet::new();
            let mut sample = None;
            let mut madrid_status = BTreeMap::new();
            for record in w.character.system.records() {
                let person = record.identity.id.as_str();
                let health = &record.health;
                let last = w.person_livelihood(person).and_then(|l| l.last_day);
                let reason = last.and_then(|l| l.food_shortfall).map(|r| r.label());
                if matches!(person, "person:historical_maria_cristina" | "person:historical_alfonso_xiii") {
                    madrid_status.insert(person, (w.government_title(madrid.as_str(), person),
                        health.current, health.death.as_ref().map(|d| d.day), reason));
                }
                let role = if prior_livelihoods.get(person).is_some_and(|r| r.0.is_some()) { "cabinet" }
                    else if previous_signers.contains(person) { "signer" } else { "other" };
                if let Some(death) = &health.death {
                    if i64::from(death.day) > observed {
                        *deaths.entry((death.cause.as_str(), role, reason)).or_insert(0usize) += 1;
                        let seats = previous_offices.iter().filter_map(|(id, holder)|
                            matches!(holder, Some(Principal::Person(p)) if p == person).then_some(id.as_str()))
                            .collect::<Vec<_>>();
                        let prior = prior_livelihoods.get(person);
                        let payroll = payroll_by_worker.get(person).copied().unwrap_or_default();
                        let last_pay = w.ledger.personal_receipts(person)
                            .find(|r| r.incoming && r.kind == "wage" && r.minute <= i64::from(death.day) * MINUTES_PER_DAY)
                            .map(|r| (r.minute / MINUTES_PER_DAY, r.id, r.amount));
                        let final_meal = last.map(|l| (l.day, l.food_shortfall, l.consecutive_shortfall_days,
                            l.food_received_milli, l.automatic_food_expense));
                        let factory=factory_lifetime.get(person).copied().unwrap_or_default();
                        println!("death {person} day {} {} prior day {observed} seats {seats:?} [cabinet/title/treasury/allowance/retail,job/employer/cash/booking/due,wallet,last wage or support,shortage] {prior:?} latest pay {last_pay:?} observed hours/accrued/paid through {day} {payroll:?} industrial hours/accrued/received through death {factory:?} final meal {final_meal:?}",
                            death.day, death.cause);
                    }
                } else if let (Some(food), Some(reason)) = (last, reason) {
                    *shortages.entry((role, reason)).or_insert(0usize) += 1;
                    if matches!(food.food_shortfall, Some(crate::formal_livelihood::FoodShortfall::InsufficientStock)) {
                        if let (Some(unit), Some(place)) = (w.market_unit_for_person(person), w.current_place(person)) {
                            let center = w.stock_center(unit, place);
                            if let Some(node) = w.macro_economy.local.get(&center) {
                                let staples = crate::formal_livelihood::MEAL_GOODS;
                                let group = if staples.iter().any(|g| w.retail_quote_at(unit, &center, g, 1).is_ok()) {
                                    "retail after close"
                                } else if staples.iter().any(|g| node.goods[*g].inventory >= 0.001) {
                                    "stock without quote"
                                } else if staples.iter().any(|g| node.public_flows(g).1 >= 0.001 || node.goods[*g].imports >= 0.001) {
                                    "net output/imports, empty close"
                                } else { "no net output/imports" };
                                *empty_shelves.entry((role, group)).or_insert(0usize) += 1;
                                if day%28==0 {short_centers.insert(center);}
                            }
                        }
                    }
                    let rank = (w.regime_office_for(person).is_some(), food.consecutive_shortfall_days, person);
                    sample = Some(sample.map_or(rank, |old| rank.max(old)));
                }
            }
            println!("day {day} deaths by cause/prior role/last shortage {deaths:?} living shortages {shortages:?}");
            if !empty_shelves.is_empty() { println!("stock shortfalls by closing supply {empty_shelves:?}"); }
            if !short_centers.is_empty() {w.report_short_ration_centers(&short_centers);}
            println!("Madrid signer {signer:?} regency {} title/health/death day/shortage {madrid_status:?}",
                w.under_regency(madrid.as_str(), "person:historical_alfonso_xiii"));
            if let Some((_, streak, person)) = sample {
                let gov = w.regime_office_for(person);
                let available = |id: &str| w.ledger.default_account(id).map(|b| b.available);
                let paid = gov.and_then(|id| w.ledger.payment(&format!("official_support:{id}:{person}:{day}"))
                    .map(|p| p.amount));
                let food = w.person_livelihood(person).unwrap().last_day.unwrap();
                let offer = food.automatic_food_offers.iter().flatten()
                    .find(|a| a.purchased_kg < a.desired_kg);
                println!("day {day} shortage {person} {streak} days {:?} food {}/{} expense {} post-settlement cash {:?} govt {gov:?} treasury {:?} paid {paid:?} current allowance {:?}",
                    food.food_shortfall, food.food_received_milli, food.food_required_milli,
                    food.automatic_food_expense, available(person), gov.and_then(available), w.official_food_allowance(person));
                if let Some(offer) = offer { println!("first unmet food offer {offer:?}"); }
                if let (Some(unit), Some(place)) = (w.market_unit_for_person(person), w.current_place(person)) {
                    let center = w.stock_center(unit, place);
                    let economy = &w.macro_economy;
                    if let Some(node) = economy.local.get(&center) {
                        let mut supply = BTreeMap::new();
                        for good in crate::formal_livelihood::MEAL_GOODS {
                            let row = node.goods[good];
                            let [sold, pending] = node.funded_household_orders(good);
                            let milli = |v: f64| (v * 1000.).floor() as i64;
                            let levels = [row.produced, node.public_flows(good).1, row.imports, sold, pending, row.inventory].map(milli);
                            if levels != [0; 6] { supply.insert(good, levels); }
                        }
                        let other = economy.local.iter().filter(|(id, n)| **id != center && n.unit == unit
                            && crate::formal_livelihood::MEAL_GOODS.iter().any(|g| n.goods[*g].inventory >= 0.001))
                            .map(|(id, _)| id).collect::<Vec<_>>();
                        let station = |id: &str| id.strip_prefix("market:center:")
                            .or_else(|| w.transport.network().area_node(unit))
                            .and_then(|p| w.transport.freight_station(p));
                        let sample = other.first().map(|id| (id, station(id)));
                        let funded = w.unfilled_meal_bids(day as u32).get(&center).map_or(0, Vec::len);
                        let incoming = economy.fulfillable_shipments().filter(|s| s.destination == unit
                            && matches!(s.settlement(), crate::formal_macro::SettlementMode::OpenMarket)
                            && crate::formal_livelihood::MEAL_GOODS.contains(&s.commodity.as_str())
                            && economy.receiving_market(s) == center).count();
                        println!("{place} {center} station {:?} staple milli [gross,net,imports,sold,pending,close] {supply:?} other domestic shelves {} sample {sample:?} inbound open shipments {incoming} current funded buyers {funded}", station(&center), other.len());
                        if day % 28 == 0 {
                            w.report_ration_site(&center,place,person);
                            let room=economy.warehouse(&center).map(|s|
                                (s.capacity_slots-economy.occupied_slots(&center).unwrap_or(s.capacity_slots),s.unpaid_centimes));
                            println!("ration deficit equivalent days lower bound {} warehouse (free slots, arrears) {room:?}",node.public_shortfall_days(28));
                        }
                        if day % 28 == 0 && streak >= 7 && funded > 0 && incoming == 0 {
                            crate::formal_bootstrap::bulk_trade::observe_meal_quotes(&w, &center);
                        }
                    }
                }
            }
            prior_livelihoods = livelihoods(&w);
            let mut activity = BTreeMap::new();
            let mut delays = BTreeMap::new();
            let mut current_wait = BTreeMap::new();
            let period_end = day % 28 == 0 || day == duration;
            if period_end {
                let (mut formations, mut strength, mut marching) = (0usize, 0u64, 0usize);
                let (mut autonomous, mut commanded) = (0usize, 0usize);
                for (id, army) in w.armies().iter().filter(|(_, a)| a.strength > 0) {
                    formations += 1;
                    strength += army.strength;
                    marching += usize::from(army.destination.is_some());
                    if w.home_commands_army(army) {
                        commanded += 1;
                        if army.destination.is_none() && !w.player_commands_army(id)
                            && w.can_order_army_march(&army.government, id) { autonomous += 1; }
                    }
                }
                let open_seats = troop_tickets.values().sum::<u64>();
                let moving = troop_tickets.iter().filter_map(|(&ticket, &seats)|
                    w.transport.moving(ticket).then_some(seats)).sum::<u64>();
                println!("day {day} army snapshot formations {formations} people {strength} marching {marching} under home command {commanded} stationary non-player with march authority {autonomous}");
                println!("day {day} all-army troop tickets snapshot open seats {open_seats} moving {moving} cumulative observed paid seats {troop_paid_seats} fares {troop_fares} seats on refunded tickets {troop_refund_seats} refunds {troop_refunds} closed without refund (join unknown) {troop_other_closed}");
                let mut signed=0;
                let mut detained=0;
                let mut gross=0.;
                let mut open = BTreeSet::new();
                let mut returning = 0.;
                let (mut custody, mut custody_net) = (0., 0.);
                for shipment in w.macro_economy().shipment_rows() {
                    if matches!(shipment.settlement(),crate::formal_macro::SettlementMode::Relief(_)) {
                        open.insert(shipment.id.as_str());
                        if shipment.relief_in_custody() {
                            custody += shipment.units;
                            custody_net += shipment.custody_units(w.clock.snapshot().total_minutes);
                            continue;
                        }
                        if shipment.carriage.as_ref().is_some_and(|c| c.returning) { returning += shipment.units; }
                        signed+=1;
                        detained+=usize::from(shipment.carriage.as_ref().is_some_and(|c|c.held));
                        gross+=shipment.units;
                    }
                }
                let pending:usize=w.macro_economy.local.values().filter_map(|n|n.public_meals.as_ref())
                    .map(|b|b.pending.len()).sum();
                println!("day {day} public relief open {signed} held {detained} loaded {gross:.3} t cumulative landed {landed:.3} t named pending {pending} kg cumulative issued {issued} kg");
                let (mut sent, mut returned, mut marine, mut expired, mut salvaged) = (0i64, 0i64, 0i64, 0i64, 0i64);
                let mut returned_net = 0.;
                let (mut resale_net, mut proceeds) = (0., 0_i128);
                let mut unresolved = BTreeMap::<&str, i64>::new();
                for (lot, (good, kg, stores)) in &relief_loads {
                    sent += *kg;
                    if open.contains(lot.as_str()) || relief_receipts.contains(lot) { continue; }
                    let cash = relief_closures.get(lot).copied();
                    match physical_exits.get(lot).copied() {
                        Some(("returned", net)) => { returned += *kg; returned_net += net * 1000.; }
                        Some(("marine", _)) => marine += *kg,
                        Some(("expired", _)) => expired += *kg,
                        Some(("salvaged", net)) if matches!(cash, Some(("salvaged", _))) => {
                            salvaged += *kg;
                            resale_net += net * 1000.;
                            proceeds += i128::from(cash.unwrap().1);
                        }
                        _ => {
                            println!("day {day} unresolved public relief {lot} {stores} {good} {kg} kg treasury receipt {cash:?}");
                            *unresolved.entry(good.as_str()).or_default() += *kg;
                        }
                    }
                }
                let gap = (sent-returned-marine-expired-salvaged) as f64 - (arrival_gross+gross+custody)*1000.;
                println!("day {day} public relief treasury custody gross/net kg {:.6}/{:.6} resold net kg {resale_net:.6} proceeds {proceeds}",
                    custody*1000., custody_net*1000.);
                println!("day {day} public relief cumulative returned to custody net kg {:.6} refunded net kg {returned_net:.6} expired gross kg {expired}",
                    return_stock.values().sum::<f64>()*1000.);
                println!("day {day} public relief cumulative kg invoiced {sent} arrival gross {:.6} net {:.6} transit loss {:.6} by food {transit_loss:?} return gross {returned} marine write-off {marine} salvage gross {salvaged} open {:.3} including returning {:.3} unresolved {gap:.6} no closing receipt {unresolved:?}",
                    arrival_gross*1000., landed*1000., transit_loss.values().sum::<f64>(), gross*1000., returning*1000.);
                w.report_ration_totals();
            }
            let mut active_projects = BTreeMap::new();
            let mut offices = BTreeMap::new();
            let mut outcomes = BTreeMap::new();
            let mut delayed = BTreeMap::new();
            let equipment_quotes = w.equipment_wait_quotes();
            let (mut links, mut nominal, mut interventions) = (0usize, 0usize, 0usize);
            let territory = w.troubled_affiliations();
            if period_end {
                let mut affected = 0usize;
                let mut points = 0u64;
                for area in territory.values().filter(|a| a.shortfall > 0) {
                    affected += 1;
                    points += u64::from(area.shortfall);
                }
                println!("day {day} garrison snapshot affected affiliations {affected} weighted shortfall points {points}");
            }
            let mut pressures = BTreeMap::new();
            let (mut charged, mut waiting, mut over_capacity, mut oldest, mut pending) = (0usize,0usize,0usize,0i64,0usize);
            for row in w.org_registry.iter() {
                if let Some(link) = row.affiliation() {
                    links += 1;
                    nominal += usize::from(link.control.get() == 0);
                    interventions += usize::from(link.intervention_day.is_some_and(|d| d > observed));
                    let id = row.id().as_str();
                    let parent = w.org_registry.live(row.parent().unwrap())?;
                    let mut observe = |cause: &'static str| {
                        let group = pressures.entry(cause).or_insert((0usize, 0usize, id));
                        group.0 += 1;
                        group.1 += usize::from(link.control.get() == 0);
                    };
                    if parent.efficiency_bp() == 0 || parent.status() != crate::org_core::Status::Active {
                        observe("parent inactive");
                    }
                    if row.efficiency_bp() == 0 { observe("child incapacitated"); }
                    if let Some(area) = territory.get(id) {
                        if area.occupied > 0 { observe("occupied"); }
                        if area.shortfall > 0 { observe("garrison shortfall"); }
                        if area.pressure() >= 60 { observe("territorial pressure >=60"); }
                    }
                    if let Some(army) = w.armies().get(id) {
                        if army.condition.arrears_days > 0 { observe("pay arrears"); }
                        if army.strength > 0 && army.supply == crate::formal_bootstrap::army::ArmySupply::CutOff {
                            observe("army cut off");
                        }
                    }
                    if row.factions().iter().any(|f| f.discontent.get() >= 60) { observe("faction discontent"); }
                    if (0..row.factions().len()).any(|i| row.demand(i).is_some_and(|d| d.progress.get() >= 60)) {
                        observe("faction demand");
                    }
                    if row.affiliation_pressure() >= 60 { observe("internal pressure >=60"); }
                }
                let motions = w.organization_motions(row.id());
                if !motions.is_empty() {
                    *activity.entry(format!("{:?}", row.kind())).or_insert(0usize) += 1;
                }
                alternatives += motions.iter().filter(|m| m.opened > observed && motions.iter()
                    .any(|other| other.number < m.number && other.decide == m.decide
                        && other.measure.subject() == m.measure.subject())).count();
                for m in motions.iter().filter(|m| m.closed.is_some_and(|d| d > observed)) {
                    let family = match m.measure {
                        Measure::Issue { .. } => "issue", Measure::Invest { .. } => "invest",
                        Measure::OpenFund => "fund", Measure::Subscriptions(_) => "dues",
                        Measure::Allocate(_) => "budget", Measure::Affiliation { .. } => "affiliation",
                        Measure::Appoint(_) | Measure::FillDesignation { .. } => "office", Measure::Levy { .. } => "levy",
                        Measure::Programme(_) | Measure::Position(..) => "platform",
                        Measure::Revoke(_) => "repeal", _ => "article",
                    };
                    *outcomes.entry(format!("{family}/{:?}", m.stage)).or_insert(0usize) += 1;
                    if m.stage == Stage::Failed {
                        println!("day {day}   failed mandate {} {} {} {}", row.id().as_str(),
                            m.number, family, m.note);
                    }
                }
                for m in motions.iter().filter(|m| m.stage.binding()) {
                    pending += 1;
                    oldest = oldest.max(day - m.decide);
                }
                if w.convened(row) {
                    let holder = w.org_registry.office_holder(row.id());
                    let post = if w.org_registry.office_is_acting(row.id()) { "acting" }
                        else { match holder.as_ref() {
                            Some(Principal::Person(_)) => "person", Some(Principal::Faction(_)) => "faction",
                            Some(Principal::Organization(_)) => "organization", None => "vacant",
                        }};
                    *offices.entry(post).or_insert(0usize) += 1;
                    if previous_offices.get(row.id()).is_some_and(|prior| *prior != holder) {
                        changed_offices += 1;
                    }
                    previous_offices.insert(row.id().clone(), holder);
                    let view = w.allocation_view(row.id().as_str())?;
                    charged += view.active;
                    if period_end {
                        for item in view.items.iter().filter(|i| i.active) {
                            *active_projects.entry(item.id.split(':').next().unwrap().to_owned()).or_insert(0usize) += 1;
                        }
                    }
                    waiting += view.items.iter().filter(|i| i.phase == AllocationPhase::Waiting).count();
                    for item in view.items.iter().filter(|i| i.phase == AllocationPhase::Waiting) {
                        *delays.entry(item.id.split(':').next().unwrap().to_owned()).or_insert(0usize) += 1;
                        for (contract, detail) in w.waiting_contracts(row.id().as_str(), item, &equipment_quotes) {
                            let key = (row.id().as_str().to_owned(), item.id.clone(), contract);
                            let first = waiting_since.get(&key).map_or(day, |&(since, _)| since);
                            if day - first >= 56 && (day == duration || day % 28 == 0) {
                                delayed.entry(item.id.split(':').next().unwrap().to_owned())
                                    .or_insert_with(|| format!("{} {} {} {detail}", row.id().as_str(),
                                        item.name, key.2));
                            }
                            current_wait.insert(key, (first, detail));
                        }
                    }
                    over_capacity += usize::from(view.active > view.capacity);
                }
            }
            observed = day;
            waiting_since = current_wait;
            println!("day {day}   offices {offices:?} observed changes {changed_offices}   closed {outcomes:?}");
            println!("day {day}   affiliation signals (current, zero control, example; overlapping) {pressures:?}");
            for (kind, detail) in delayed { println!("day {day}   56d wait {kind}   {detail}"); }
            let prolonged = waiting_since.values().filter(|(since, _)| day - since >= 56).count();
            let longest = waiting_since.iter().min_by_key(|(_, (since, _))| *since)
                .map(|(key, (since, detail))| (key, day - since, detail));
            println!("day {day}   affiliations {links} no control {nominal} intervened {interventions}   waiting samples 56d+ {prolonged} longest {longest:?}");
            let counts = w.council_totals();
            assert_eq!(counts.approved, counts.completed + counts.failed + counts.revoked + pending as u64);
            println!("day {day}   rival filings {alternatives}   waiting by need {delays:?}");
            let (rules, paid, debits, paper, balance) = w.recent_subscription_activity(day);
            let (eligible, accounts, short, quoted) = w.subscription_pipeline(day);
            println!("day {day}   eligible rolls {eligible} with accounts {accounts} paper budget gaps {short} collectible shelf gaps {quoted}");
            println!("day {day}   member rules {rules} paid in 28d {paid} centimes {debits} paper milli {paper} fund cash {balance}");
            if period_end {
                let (open,spare,stocked,late)=w.subscription_windows(day)?;
                println!("day {day}   due paper gaps {open} with member surplus {spare} also quoted {stocked}   paid after review day in 28d {late}");
                let requests=w.paper_orders()?;
                let inbound=w.inbound_book();
                let mut totals=[0_f64;7];
                let mut gaps=BTreeSet::new();
                for (center,&quantity) in &requests {
                    let node=&w.macro_economy.local[center];
                    let row=&node.goods["paper"];
                    let arriving=inbound.all.get(&(center.clone(),"paper".into())).copied().unwrap_or_default();
                    let foreign=node.paper_forwarded.map_or(0.,|(_,n)|n);
                    if quantity>row.inventory+arriving+foreign {gaps.insert(center.as_str());}
                    for (sum,n) in totals.iter_mut().zip([quantity,row.inventory,arriving,foreign,row.produced,row.imports,row.exports]) {
                        *sum+=n;
                    }
                }
                let mut mills=BTreeSet::new();
                let mut reasons=BTreeMap::<String,usize>::new();
                let mut sample=None;
                for (plant,_) in w.industrial_plants().filter(|(p,_)|p.outputs.contains_key("paper")) {
                    let Ok(center)=w.credit_center(plant) else {continue};
                    if !gaps.contains(center.as_str()) {continue;}
                    mills.insert(center);
                    if let Some(stop)=w.stopped_plant_attributions().get(&plant.firm()) {
                        *reasons.entry(format!("{:?}",stop.reason)).or_default()+=1;
                        if sample.is_none() {
                            sample=stop.assessment.as_ref().map(|a|(plant.firm(),a.commissioned_batches,
                                a.missing_materials.first(),a.replacement_margin,a.available_cash,a.required_cash));
                        }
                    }
                }
                println!("day {day} paper order sites {} milli [requested,shelf,inbound,commissioned elsewhere,output,imports,exports] {:?} uncovered {} with mills {} last shift stops {reasons:?} sample (firm,batches,missing,margin,cash,required) {sample:?}",
                    requests.len(),totals.map(|n|(n*1000.).round() as i64),gaps.len(),mills.len());
            }
            println!("day {day}   {:?}   active or historical {:?}   named {}   delta {}   step ms {:?}",
                w.council_totals(), activity, w.named_people().count(), actual - authorized, timings);
            println!("day {day}   pending {pending} oldest {oldest}   occupied {charged} waiting {waiting} over capacity {over_capacity}   office/affiliation/council/allocation us {phases:?}");
            if period_end {
                let days = (day - window_start + 1) as u128;
                let outside = elapsed_us.saturating_sub(segments.iter().sum());
                let seconds = elapsed_us.max(1) as f64 / 1_000_000.;
                println!("days {window_start}..{day}   step us total {elapsed_us} mean {} days/s {:.3}   work/enterprise/livelihood/health/market us total {segments:?} mean {:?} outside mean {}   office/affiliation/council/allocation mean us {:?}",
                    elapsed_us / days, days as f64 / seconds, segments.map(|v| v / days),
                    outside / days, organization_us.map(|v| v / days));
                #[cfg(feature = "baseline-profile")]
                {
                    println!("days {window_start}..{day}   tail/orders/AI/finance/army/admin/events mean us {:?}",
                        extra_us.map(|v| v / days));
                    extra_us.fill(0);
                }
                // Live receipts can be archived. Endpoint counts are not
                // period flows. Read existing rows without cloning cargo.
                let freight = w.ledger.freight_transaction_counts();
                let macro_lots = w.macro_economy.shipment_rows().count();
                let active = active_projects.values().sum::<usize>();
                println!("days {window_start}..{day}   cargo arrivals {arrivals} per day {:.2} per step second {:.2} open market deliveries {market_trades} per day {:.2}   end market shipments {macro_lots} retained freight purchase/sale/carrier receipts {freight:?} ledger postings {}   occupied slots {charged} active projects {active} by kind {active_projects:?}",
                    arrivals as f64 / days as f64, arrivals as f64 / seconds, market_trades as f64 / days as f64, w.ledger.posting_count());
                window_start = day + 1;
                elapsed_us = 0;
                segments.fill(0);
                organization_us.fill(0);
                arrivals = 0;
                market_trades = 0;
            }
            timings.clear();
            phases.clear();
        }
        if day == 28 || day % 90 == 0 {
            let subscriptions = w.recent_subscription_activity(day);
            let totals = w.council_totals();
            let sites = check_sites(&w)?;
            let before = w.ledger.cash_conservation();
            let saved = serde_json::from_value(w.snapshot())?;
            drop(w);
            w = data.restore_native(saved)?;
            assert_eq!(sites, check_sites(&w)?);
            assert_eq!(totals, w.council_totals());
            w.advance_councils()?;
            assert_eq!(totals, w.council_totals());
            assert_eq!(w.ledger.cash_conservation(), before);
            assert_eq!(w.recent_subscription_activity(day), subscriptions);
            println!("day {day}   reload {sites} active industrial sites   same-day cash and decisions unchanged");
        }
    }
    assert!(w.council_totals().completed > 0);
    assert_eq!(w.council_totals().agreements, 0);
    assert!(w.named_people().count() <= original);
    w.validate_councils()?;
    w.validate_allocations()?;
    Ok(())
}
