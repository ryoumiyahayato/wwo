use super::super::{FundPayment, OrganizationRole};
use super::*;
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};

const SHOP: &str = "organization:opening_paris_workshop";
const UK: &str = "british_isles_1900";
const CHARTER: Charter =
    Charter { quorum: 1, entry_fee: 10, daily_capacity: 1, split_bp: 3000, reunion_bp: 1000, persistence: 2 };
const PLATFORM: Platform = Platform { program: [2000; 4], appeal: [300; 5], culture: 80, faith: 80 };

fn registration(world: &InitialWorld, charter: Charter) -> CivicRegistration {
    CivicRegistration {
        anchor: world.government_scaffold_for_polity(UK).unwrap().anchor,
        place: world.player_current_place().unwrap().into(),
        name: "劳工协会".into(),
        kind: OrganizationKind::PoliticalParty,
        legality: CivicLegality::Legal,
        charter,
        platform: PLATFORM,
    }
}

fn quote(wage: i64) -> CivicClose {
    CivicClose {
        wage,
        basket: 10,
        office_fee: 1,
        provider: SHOP.into(),
        applicants: BTreeSet::new(),
        dissenters: BTreeSet::new(),
    }
}

// Move existing personal cash to real local signers. The opening directory
// does not endow officers with subscription money.
fn local_signers(world: &mut InitialWorld, count: usize) -> BTreeSet<String> {
    let people: BTreeSet<_> = world
        .named_people()
        .filter(|&p| {
            p != world.player
                && world.current_place(p) == world.player_current_place()
                && world.person_age_years(p).is_ok_and(|a| a >= 18)
        })
        .take(count)
        .map(str::to_owned)
        .collect();
    assert_eq!(people.len(), count);
    let payer = world.balance().unwrap().account_id.to_owned();
    for p in &people {
        let to = world.personal_fund(p).unwrap();
        world.ledger.transfer(&format!("subscription:{p}"), &payer, &to, 50, 0, "service_fee", SHOP).unwrap();
    }
    people
}

fn close(world: &mut InitialWorld, key: &str, q: CivicClose) {
    let before = world.ledger.cash_conservation();
    world.queue_civic_close(key, q).unwrap();
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.settle_civic_closes().unwrap();
    assert_eq!(world.ledger.cash_conservation(), before);
}

#[test]
fn funded_founding_and_admission_use_only_signed_local_accounts() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let reg = registration(&world, CHARTER);
    let mut applicants = local_signers(&mut world, 2);
    let first = applicants.pop_first().unwrap();
    let key = world.register_civic_network("late", reg, BTreeSet::new()).unwrap();
    let id = chapter_id(&key, 1);
    let q = CivicClose { applicants: BTreeSet::from([first.clone()]), ..quote(10) };
    close(&mut world, &key, q.clone());
    assert!(world.organization(&id).is_none());
    close(&mut world, &key, CivicClose { wage: 9, ..q.clone() });
    assert_eq!(world.organization_fund(&id).unwrap().cash, 10);
    assert!(world.queue_civic_close(&key, q).is_err());
    close(&mut world, &key, CivicClose { applicants, ..quote(8) });
    assert_eq!(world.organization_fund(&id).unwrap().cash, 19);
    assert_eq!(world.organization_members(&id).len(), 2);
    assert_eq!(world.civic_legality(&id), Some(CivicLegality::Legal));
    assert!(!world.can_join_local_association(&id));
    assert!(world.leave_civic_chapter(&id, "person:unknown").is_err());
    world.leave_civic_chapter(&id, &first).unwrap();
    assert_eq!(world.organization_members(&id).len(), 1);
    assert_eq!(world.civic_leader(&id), None);
    let remaining = world.civic_chapter(&id).unwrap().members.first().unwrap().clone();
    assert_eq!(world.effective_organization_role(&id, &remaining), Some(OrganizationRole::Member));
    assert!(world.post_organization_payment("contact", &id, &remaining, 1, FundPayment::Service { enterprise: SHOP }).is_err());
    assert!(world.post_organization_payment("former", &id, &first, 2, FundPayment::Dues).is_err());
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    assert_eq!(world.civic_leader(&id), Some(remaining.as_str()));
    let seat = world.market_org_id(&id).unwrap();
    assert!(!world.org_registry.office_is_acting(&seat));
    assert_eq!(world.civic_chapter(&id).unwrap().coordinator, remaining);
    world.validate_offices().unwrap();
}

#[test]
fn chapter_resignation_waits_for_another_signed_member_before_election() {
    use crate::org_core::{OfficeCommand, Principal};
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let applicants = local_signers(&mut world, 1);
    let successor = applicants.first().unwrap().clone();
    let player = world.player.clone();
    let reg = registration(&world, CHARTER);
    let key = world.register_civic_network("resign", reg, BTreeSet::from([player.clone()])).unwrap();
    let id = chapter_id(&key, 1);
    let seat = world.market_org_id(&id).unwrap();
    let count = world.named_people().count();
    world.issue_office_command(&seat, OfficeCommand::Resign).unwrap();
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.advance_offices().unwrap();
    let vacant = world.org_registry.office(&seat).unwrap();
    assert!(vacant.incumbent.is_none());
    assert_eq!(vacant.predecessor, Some(Principal::Person(player.clone())));
    assert!(matches!(vacant.acting, Some(Principal::Faction(_))));
    assert_eq!(world.civic_leader(&id), None);
    assert!(world.post_organization_payment("former", &id, &player, 1,
        FundPayment::Service { enterprise: SHOP }).is_err());
    close(&mut world, &key, CivicClose { applicants, ..quote(8) });
    world.advance_offices().unwrap();
    let elected = world.org_registry.office(&seat).unwrap();
    assert_eq!(elected.incumbent, Some(Principal::Person(successor.clone())));
    assert!(elected.acting.is_none());
    assert_eq!(world.civic_leader(&id), Some(successor.as_str()));
    assert_eq!(world.named_people().count(), count);
    world.validate_offices().unwrap();
}

#[test]
fn failed_entry_payment_removes_the_new_account_and_does_not_consume_an_id() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let reg = registration(&world, CHARTER);
    let key = format!("movement_{}_first", reg.anchor.0);
    let id = chapter_id(&key, 1);
    let p = world.player.clone();
    let signers = BTreeSet::from([p.clone()]);
    let from = world.personal_fund(&p).unwrap();
    let to = world.enterprise_account(SHOP).unwrap();
    world.ledger.transfer(&format!("civic_open:{key}:{p}"), &from, &to, 1, 0, "service_fee", SHOP).unwrap();
    let before = world.ledger.snapshot();
    assert!(world.register_civic_network("first", reg.clone(), signers.clone()).is_err());
    assert!(world
        .register_civic_network(
            "poor",
            CivicRegistration { charter: Charter { entry_fee: MAX_AMOUNT, ..CHARTER }, ..reg.clone() },
            signers.clone()
        )
        .is_err());
    assert!(world
        .register_civic_network("wrong", CivicRegistration { kind: OrganizationKind::Government, ..reg }, signers)
        .is_err());
    assert!(world.organization(&id).is_none() && world.civic_registration(&key).is_none());
    assert!(world.ledger.default_account(&id).is_none());
    assert!(world.ledger.snapshot() == before);
}

#[test]
fn persistent_minority_moves_real_people_and_only_unreserved_cash_then_reunites() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let signers = local_signers(&mut world, 5);
    let minority = signers.iter().rev().take(2).cloned().collect::<BTreeSet<_>>();
    let r = registration(&world, Charter { quorum: 2, ..CHARTER });
    let officer = world
        .government_cabinet(&world.government_scaffold(r.anchor).unwrap().organization)
        .unwrap()
        .members()
        .next()
        .unwrap()
        .to_owned();
    let key = world.register_civic_network("split", r, signers.clone()).unwrap();
    let parent = chapter_id(&key, 1);
    let child = chapter_id(&key, 2);
    world.set_civic_mandate(&parent, &officer, true).unwrap();
    world.post_organization_payment("hold", &parent, signers.first().unwrap(), 5, FundPayment::Reserve).unwrap();
    let q = CivicClose { dissenters: minority.clone(), ..quote(8) };
    for day in [q.clone(), quote(8), q.clone()] {
        close(&mut world, &key, day);
        assert_eq!(world.civic_chapters(&key).count(), 1);
    }
    close(&mut world, &key, q);
    let c = world.civic_chapter(&child).unwrap();
    assert_eq!(c.members, minority);
    assert!(!c.represented());
    assert!(world.civic_chapter(&parent).unwrap().represented());
    assert!(c.members.is_disjoint(&world.civic_chapter(&parent).unwrap().members));
    assert_eq!(world.organization_fund(&child).unwrap().cash, 16);
    let b = world.organization_fund(&parent).unwrap();
    assert_eq!((b.cash, b.reserved), (30, 5));
    close(&mut world, &key, quote(10));
    assert_eq!(world.civic_retirement(&child).unwrap().successor.as_ref(), Some(&parent));
    assert_eq!(world.civic_chapter(&parent).unwrap().members, signers);
    assert_eq!(world.organization_fund(&parent).unwrap().cash, 44);
    assert_eq!(world.organization_fund(&child).unwrap().cash, 0);
    assert!(world.organization(&child).is_none());
}

#[test]
fn dormant_chapter_releases_unsigned_paper_order() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::{AllocationChange, AllocationPhase, Satisfaction};
    let mut w = WorldBootstrap::load()?.create(UK)?;
    let signers = local_signers(&mut w, 2);
    let r = registration(&w, Charter { quorum: 2, daily_capacity: 2, ..CHARTER });
    let key = w.register_civic_network("paper_exit", r, signers.clone())?;
    let id = chapter_id(&key, 1);
    let before = w.allocation_view(&id)?.active;
    w.apply_player_allocation(&id, AllocationChange::Target("office".into(), Some(Satisfaction::Full)))?;
    w.apply_allocation(&id, AllocationChange::Start("office".into()))?;
    let serial = w.allocation_serial(&id, "office").unwrap();
    assert_eq!(w.allocation_view(&id)?.active, before + 1);
    w.leave_civic_chapter(&id, signers.last().unwrap())?;
    assert_eq!(w.civic_state(&id), Some(CivicState::Dormant));
    let cash = w.organization_fund(&id).unwrap().cash;
    w.advance_allocations()?;
    assert_eq!(w.allocation_phase(&id, "office", serial), Some(AllocationPhase::Failed));
    assert_eq!(w.allocation_view(&id)?.active, before);
    assert_eq!(w.organization_fund(&id).unwrap().cash, cash);
    assert_eq!(w.organization_procurements(&id).count(), 0);
    assert!(w.apply_allocation(&id, AllocationChange::Start("activity".into())).is_err());
    Ok(())
}

#[test]
fn dormancy_recovery_insolvency_refund_remainder_and_rebirth() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let signers = local_signers(&mut world, 5);
    let r = registration(&world, Charter { daily_capacity: 2, ..CHARTER });
    let key = world.register_civic_network("decline", r, signers.clone()).unwrap();
    let id = chapter_id(&key, 1);
    close(&mut world, &key, quote(11));
    assert_eq!(world.civic_state(&id), Some(CivicState::Dormant));
    let coordinator = world.civic_leader(&id).unwrap().to_owned();
    assert!(world
        .post_organization_payment("inactive", &id, &coordinator, 1, FundPayment::Service { enterprise: SHOP })
        .is_err());
    close(&mut world, &key, quote(9));
    assert_eq!(world.civic_state(&id), Some(CivicState::Active));
    let crisis = CivicClose { office_fee: 60, ..quote(9) };
    close(&mut world, &key, crisis.clone());
    assert_eq!(world.civic_state(&id), Some(CivicState::Bankrupt));
    let last = signers.first().unwrap();
    let before = world.ledger.default_account(last).unwrap().cash;
    close(&mut world, &key, crisis);
    assert_eq!(world.civic_state(&id), Some(CivicState::Dissolved));
    assert_eq!(world.ledger.default_account(last).unwrap().cash, before + 48);
    assert_eq!(world.civic_retirement(&id).unwrap().returned, 48);
    assert!(world.leave_civic_chapter(&id, last).is_err());
    assert!(world.post_organization_payment("late", &id, last, 1, FundPayment::Dues).is_err());
    close(&mut world, &key, CivicClose { applicants: signers, ..quote(9) });
    assert!(world.organization(&chapter_id(&key, 2)).is_some());
    assert!(world.organization(&id).is_none());
}

#[test]
fn historical_confirmed_roll_retires_once_and_stays_retired_after_restore() {
    use crate::formal_bootstrap::character_actions::CharacterAction;

    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let id = "organization:civic_uk_liberal";
    let p = world.player.clone();
    let before = world.ledger.cash_conservation();
    let signers = BTreeSet::from([p.clone()]);
    assert!(world.enroll_opening_civic(id, CHARTER, PLATFORM, signers.clone()).is_err());
    let join = CharacterAction::Join { organization: id.into(), covert: false };
    let action = world.start_character_action(&p, join.clone()).unwrap();
    world.cancel_character_action(&p, action).unwrap();
    world.join_local_association(id).unwrap();
    world.enroll_opening_civic(id, CHARTER, PLATFORM, signers).unwrap();
    assert!(world.quote_character_action(&p, &join).is_err());
    assert_eq!(world.player_organization_role(id), Some(OrganizationRole::Coordinator));
    world.post_organization_payment("frozen", id, &p, 3, FundPayment::Reserve).unwrap();
    assert!(world.leave_local_association(id).is_err());
    assert_eq!(world.organization_fund(id).unwrap().cash, 10);
    world
        .post_organization_payment("release", id, &p, 3, FundPayment::Relief { reservation: "frozen", member: &p })
        .unwrap();
    world.leave_local_association(id).unwrap();
    assert_eq!(world.ledger.cash_conservation(), before);
    let mut saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(restored.snapshot() == saved);
    assert!(restored.character_action(action).is_some());
    assert!(restored.organization(id).is_none() && restored.organizations().all(|o| o.id != id));
    assert!(restored.civic_legality(id).is_none() && restored.civic_leader(id).is_none());
    assert_eq!(restored.organization_fund(id).unwrap().cash, 0);
    saved["organization_members"]["civic_registry"]["retired"][id]["returned"] = 1.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}

#[test]
fn pending_close_splits_at_world_boundary_and_native_restore_rebuilds_both_rolls() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let signers = local_signers(&mut world, 4);
    let r = registration(&world, Charter { quorum: 2, persistence: 1, ..CHARTER });
    let key = world.register_civic_network("restore", r, signers.clone()).unwrap();
    let q = CivicClose { dissenters: signers.iter().take(2).cloned().collect(), ..quote(8) };
    world.queue_civic_close(&key, q.clone()).unwrap();
    assert!(world.queue_civic_close(&key, q).is_err());
    let saved = world.snapshot();
    let mut restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(saved == restored.snapshot());
    restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let child = chapter_id(&key, 2);
    assert_eq!(restored.organization_fund(&child).unwrap().cash, 19);
    let mut split = restored.snapshot();
    let mut again = bootstrap.restore_native(serde_json::from_value(split.clone()).unwrap()).unwrap();
    assert!(again.snapshot() == split);
    assert_eq!(again.organization_members(&child).len(), 2);
    again.queue_civic_close(&key, quote(10)).unwrap();
    again.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let merged = bootstrap.restore_native(serde_json::from_value(again.snapshot()).unwrap()).unwrap();
    assert_eq!(merged.civic_state(&child), Some(CivicState::Dissolved));
    assert_eq!(merged.organization_fund(&chapter_id(&key, 1)).unwrap().cash, 37);
    split["organization_members"]["civic_registry"]["networks"][&key]["serial"] = 1.into();
    assert!(bootstrap.restore_native(serde_json::from_value(split).unwrap()).is_err());
}

#[test]
fn all_151_jurisdictions_register_by_district_without_inventing_members_or_money() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let mut seats = BTreeMap::new();
    for (region, &district) in &world.district_resources.by_region {
        if let Some(g) = world.district_government_scaffold(district) {
            seats.entry(g.anchor).or_insert_with(|| region.clone());
        }
    }
    assert_eq!(seats.len(), 151);
    let before = world.ledger.snapshot();
    let template = registration(&world, CHARTER);
    for (anchor, place) in seats {
        let r = CivicRegistration { anchor, place, ..template.clone() };
        let key = world.register_civic_network("common", r, BTreeSet::new()).unwrap();
        assert_eq!(world.civic_registration(&key).unwrap().anchor, anchor);
        assert_eq!(world.civic_chapters(&key).count(), 0);
    }
    assert!(world.ledger.snapshot() == before);
    let saved = world.snapshot();
    assert!(bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap().snapshot() == saved);
}

#[test]
fn final_cohort_receives_odd_centimes_in_stable_identity_order() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let members = local_signers(&mut world, 3);
    let r = registration(&world, Charter { daily_capacity: 3, ..CHARTER });
    let key = world.register_civic_network("refund", r, members.clone()).unwrap();
    let id = chapter_id(&key, 1);
    let balances = || members.iter().map(|p| world.ledger.default_account(p).unwrap().cash).collect::<Vec<_>>();
    let before = balances();
    close(&mut world, &key, quote(11));
    let paid: Vec<_> =
        members.iter().zip(before).map(|(p, n)| world.ledger.default_account(p).unwrap().cash - n).collect();
    assert_eq!(paid, [10, 10, 9]);
    assert_eq!(world.organization_fund(&id).unwrap().cash, 0);
    assert_eq!(world.civic_retirement(&id).unwrap().returned, 29);
}

#[test]
fn split_with_new_dues_never_spends_an_incoming_credit_or_bills_the_new_branch() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let mut members = local_signers(&mut world, 3);
    let applicants = BTreeSet::from([members.pop_last().unwrap()]);
    let dissenters = BTreeSet::from([members.last().unwrap().clone()]);
    let r = registration(&world, Charter { persistence: 1, ..CHARTER });
    let key = world.register_civic_network("admission", r, members).unwrap();
    let parent = chapter_id(&key, 1);
    let child = chapter_id(&key, 2);
    close(&mut world, &key, CivicClose { office_fee: 20, applicants, dissenters, ..quote(9) });
    assert_eq!(world.organization_fund(&parent).unwrap().cash, 7);
    assert_eq!(world.organization_fund(&child).unwrap().cash, 3);
}

#[test]
fn conflicting_split_receipt_rolls_back_the_office_bill_and_child_identity() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let members = local_signers(&mut world, 2);
    let dissenters = BTreeSet::from([members.last().unwrap().clone()]);
    let r = registration(&world, Charter { persistence: 1, ..CHARTER });
    let key = world.register_civic_network("collision", r, members.clone()).unwrap();
    let child = chapter_id(&key, 2);
    let tx = format!("civic_day:{key}:1:split:{child}");
    let from = world.personal_fund(&world.player).unwrap();
    let to = world.enterprise_account(SHOP).unwrap();
    world.ledger.transfer(&tx, &from, &to, 1, 0, "service_fee", SHOP).unwrap();
    world.queue_civic_close(&key, CivicClose { dissenters, ..quote(9) }).unwrap();
    let prior = world.ledger.snapshot();
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    assert!(world.settle_civic_closes().is_err());
    assert!(world.ledger.snapshot() == prior);
    assert!(world.organization(&child).is_none());
    assert_eq!(world.civic_chapter(&chapter_id(&key, 1)).unwrap().members, members);
}

#[test]
fn b3_retired_paid_civic_research_and_mandate_restore_without_successor_or_refund() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::{AllocationChange, Satisfaction};
    let b=WorldBootstrap::load()?;
    let mut w=b.create(UK)?;
    let id="organization:civic_uk_liberal";
    let peer="organization:opening_london_merchant";
    let p=w.player.clone();
    w.join_local_association(id)?;
    w.enroll_opening_civic(id,CHARTER,PLATFORM,BTreeSet::from([p.clone()]))?;
    let actor=w.balance().unwrap().account_id.to_owned();
    let source=w.ledger.cash_accounts().filter(|(_,r,n)|*r=="r1_cohort" && *n>=1_000_000)
        .max_by_key(|(_,_,n)|*n).unwrap().0.to_owned();
    let minute=w.clock.snapshot().total_minutes;
    let cash=w.ledger.cash_conservation();
    w.ledger.transfer("fixture:retirement:contribution",&source,&actor,1_000_000,minute,
        "service_fee","research-roundtrip")?;
    w.post_organization_payment("mandated_contribution",id,&p,1_000_000,FundPayment::Dues)?;
    w.apply_allocation(id,AllocationChange::Target("civic_research_budget".into(),Some(Satisfaction::Full)))?;
    let (payer,market,cap)=w.autonomous_civic_research_funds(id).expect("serving coordinator and confirmed fund");
    let tech=w.eligible_research(id).filter(|(_,r,_)|i64::from(r.research_days)<=cap)
        .find(|(k,_,_)|!w.technology_known_by(peer,k,w.clock.current_day())).unwrap().0.to_owned();
    let before=w.organization_fund(id).unwrap().cash;
    w.start_research(id,&tech)?;
    let fee=i64::from(w.research_progress(id).unwrap().required_days);
    let receipt=format!("research:{id}:{tech}:{minute}:0");
    assert_eq!(w.organization_fund(id).unwrap().cash,before-fee);
    w.leave_local_association(id)?;
    assert!(w.civic_retired(id) && w.organization(id).is_none());
    assert_eq!(w.civic_retirement(id).unwrap().returned,before-fee,"only remaining real cash is repaid");
    let saved:serde_json::Value=w.snapshot();
    let restored=b.restore_native(serde_json::from_value(saved)?)?;
    let row=restored.snapshot();
    assert_eq!(row["technology"][id]["retired_project"]["technology"].as_str(),Some(tech.as_str()));
    assert!(restored.research_progress(id).is_none() && restored.autonomous_civic_research_funds(id).is_none());
    assert!(!restored.technology_known_by(peer,&tech,restored.clock.current_day()));
    assert!(restored.retained_research_payments().any(|p|p==receipt));
    assert!(restored.ledger.has_payment(&receipt,&payer,&format!("account:market_receipts:{market}"),fee,"research",&tech));
    assert_eq!(restored.ledger.cash_conservation(),cash);
    eprintln!("ORG_RESEARCH retired={id} project={tech} paid={fee} retained_receipt={receipt} refund_of_surplus={} grant_to_peer=false",before-fee);
    Ok(())
}
