use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

// The simulation uses four-year terms for regularly elected heads. Vacancies can be filled immediately.
const ELECTED_TERM: i64 = 1461 * MINUTES_PER_DAY;

#[derive(PartialEq, Eq)]
pub(super) enum Electorate { Ruler, Cabinet, Residents, WorkerDelegates }

impl GovernmentProposal {
    pub(super) fn electorate_under(&self, clauses: GovernanceClauses) -> Electorate {
        use Electorate::*;
        match self {
            Self::Transfer { path: PowerTransfer::RoyalAppointment, .. } => return Ruler,
            Self::Transfer { path: PowerTransfer::CommitteeSelection, .. } => return Cabinet,
            Self::Amend(_) if clauses.central == CentralDecision::Monarch => return Ruler,
            // Changing the ownership settlement requires the consent of those who administer it.
            Self::Amend(Amendment::Property(_)) => match clauses.property {
                PropertySystem::StateControl => return Cabinet,
                PropertySystem::PublicRationing => return WorkerDelegates,
                PropertySystem::PrivateMarket => (),
            },
            _ => (),
        }
        if clauses.local == LocalGovernance::Gentry
            || clauses.central == CentralDecision::VanguardParty && !matches!(self, Self::Transfer { path: PowerTransfer::Election, .. }) {
            return Cabinet;
        }
        if clauses.local == LocalGovernance::ElectedCouncils { Residents } else { WorkerDelegates }
    }

    pub(super) fn vacancy_electorate(&self, clauses: GovernanceClauses, has_leader: bool, has_cabinet: bool) -> Electorate {
        let franchise = self.electorate_under(clauses);
        if !matches!(self, Self::Transfer { .. }) { return franchise; }
        // The surviving cabinet can settle a vacant crown's appointments.
        // An extinguished royal cabinet has no mandate to invent a new dynasty.
        if franchise == Electorate::Ruler && !has_leader && has_cabinet {
            return Electorate::Cabinet;
        }
        if franchise == Electorate::Cabinet && !has_cabinet {
            return match clauses.local {
                LocalGovernance::ElectedCouncils => Electorate::Residents,
                LocalGovernance::WorkersPeasantsSoldiers => Electorate::WorkerDelegates,
                LocalGovernance::Gentry => Electorate::Cabinet,
            };
        }
        franchise
    }
}

impl InitialWorld {
    fn eligible_resident(&self, government: &str, cabinet: &Cabinet, person: &str) -> bool {
        let Some(unit) = self.population.unit_for_person(person) else { return false };
        if !self.person_age_years(person).is_ok_and(|age| age >= 18) { return false; }
        if cabinet.contains(person) { return true; }
        if self.regime_office_for(person).is_some() { return false; }
        // A rival's electorate is drawn from the districts under its actual control.
        let place = self.person_home(person);
        if let Some(district) = place.and_then(|id| self.administrative_opening.places.get(id))
            .and_then(|id| self.administration().get(*id)).and_then(|row| row.controlling_government_org_id.as_deref()) {
            return district == government;
        }
        let polity = self.political_organization(government).and_then(|org| org.opening_polity_id.as_deref())
            .and_then(|id| id.strip_prefix("state:"));
        polity.is_some_and(|id| self.sources.polity_population_bindings().get(id)
            .is_some_and(|parent| parent == unit || self.population.parent_unit(unit) == Some(parent.as_str())))
    }

    fn government_electorate(&self, id: &str, cabinet: &Cabinet, clauses: GovernanceClauses, proposal: &GovernmentProposal) -> BTreeSet<String> {
        let franchise = proposal.vacancy_electorate(clauses,
            cabinet.leader.as_ref().is_some_and(|p| self.population.unit_for_person(p).is_some()),
            cabinet.members().any(|p| self.population.unit_for_person(p).is_some()));
        if franchise == Electorate::Ruler {
            return cabinet.leader.iter().filter(|p| self.population.unit_for_person(p).is_some()).cloned().collect();
        }
        let mut electorate: BTreeSet<_> = cabinet.members().filter(|p| self.population.unit_for_person(p).is_some()).map(str::to_owned).collect();
        if franchise == Electorate::Cabinet { return electorate; }
        electorate.extend(self.named_people().filter(|person| self.eligible_resident(id, cabinet, person))
            .filter(|person| franchise == Electorate::Residents ||
                self.service.named_target(person).is_some() || self.work.contract(&self.work_opening, person).is_some())
            .map(str::to_owned));
        electorate
    }

    fn may_manage_government_motion(&self, id: &str, gov: &Government, actor: &str, proposal: &GovernmentProposal) -> bool {
        if self.political_successor(id).is_some() { return false; }
        if self.regime_office_for(actor) == Some(id) { return true; }
        // Only an eligible incoming head may initiate or execute a constitutional
        // transfer after every incumbent is gone. This never authorizes amendments.
        !gov.cabinet().members().any(|person| self.population.unit_for_person(person).is_some())
            && matches!(proposal, GovernmentProposal::Transfer { path, incoming }
                if gov.clauses().permits_transfer(*path) && incoming.leader.as_deref() == Some(actor))
            && self.eligible_resident(id, gov.cabinet(), actor)
            && self.government_electorate(id, gov.cabinet(), gov.clauses(), proposal).contains(actor)
    }

    fn may_complete_vacancy_transfer(&self, id: &str, gov: &Government, actor: &str, motion: &GovernmentMotion) -> bool {
        self.political_successor(id).is_none()
            && !gov.cabinet().leader.as_ref().is_some_and(|person| self.population.unit_for_person(person).is_some())
            && self.population.known_dead(&motion.proposer)
            && motion.approvals.len() > motion.electorate.len() / 2
            && matches!(&motion.proposal, GovernmentProposal::Transfer { incoming, .. }
                if incoming.leader.as_deref() == Some(actor))
            && self.eligible_resident(id, gov.cabinet(), actor)
    }

    fn check_government_proposal(&self, id: &str, gov: &Government, proposal: &GovernmentProposal) -> io::Result<()> {
        match proposal {
            GovernmentProposal::Amend(amendment) if gov.clauses() == gov.clauses().amended(*amendment) =>
                Err(invalid("amendment must change one article")),
            GovernmentProposal::Transfer { path, incoming } => {
                if !gov.clauses().permits_transfer(*path) || incoming.leader.is_none() || !incoming.valid()
                    || incoming == gov.cabinet() || incoming.members().any(|person| !self.eligible_resident(id, gov.cabinet(), person)) {
                    return Err(invalid("transfer or nominees do not qualify under the articles in force"));
                }
                if *path == PowerTransfer::Election && gov.cabinet().leader.as_ref().is_some_and(|person| self.population.unit_for_person(person).is_some())
                    && gov.elected_since().is_some_and(|since| self.clock.snapshot().total_minutes - since < ELECTED_TERM) {
                    return Err(invalid("the incumbent's elected term has not expired"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn propose_government_change(&mut self, id: &str, actor: &str, proposal: GovernmentProposal) -> io::Result<()> {
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        if !self.may_manage_government_motion(id, gov, actor, &proposal) || gov.motion.is_some() {
            return Err(invalid("proposal requires a serving officer or a qualified vacancy successor and an unoccupied agenda"));
        }
        self.check_government_proposal(id, gov, &proposal)?;
        let electorate = self.government_electorate(id, gov.cabinet(), gov.clauses(), &proposal);
        if electorate.is_empty() { return Err(invalid("no eligible electorate")); }
        let approvals = electorate.contains(actor).then(|| actor.to_owned()).into_iter().collect();
        let introduced_record_count = Some(gov.records.len());
        self.regime.governance.0.get_mut(id).unwrap().motion = Some(GovernmentMotion {
            proposer: actor.into(), proposal, electorate, approvals, introduced_minute: self.clock.snapshot().total_minutes,
            introduced_record_count, rejections: BTreeSet::new(), crisis_reference: None,
        });
        Ok(())
    }

    pub fn vote_government_change(&mut self, id: &str, voter: &str, approve: bool) -> io::Result<()> {
        if self.political_successor(id).is_some() || self.population.unit_for_person(voter).is_none() {
            return Err(invalid("government or voter is inactive"));
        }
        let gov = self.regime.governance.0.get_mut(id).ok_or_else(|| invalid("unknown government"))?;
        let motion = gov.motion.as_mut().ok_or_else(|| invalid("no pending government proposal"))?;
        if !motion.electorate.contains(voter) { return Err(invalid("person has no vote on this proposal")); }
        if approve {
            motion.rejections.remove(voter);
            motion.approvals.insert(voter.to_owned());
        } else {
            motion.approvals.remove(voter);
            motion.rejections.insert(voter.to_owned());
        }
        let vacancy_mandate_lost = motion.introduced_record_count.is_some_and(|cursor| cursor < gov.records.len())
            && motion.approvals.len() <= motion.electorate.len() / 2;
        if motion.rejections.len() > motion.electorate.len() / 2 || vacancy_mandate_lost {
            gov.motion = None;
        }
        self.refresh_crisis_reform_choices();
        Ok(())
    }

    pub fn withdraw_government_change(&mut self, id: &str, officer: &str) -> io::Result<()> {
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        let motion = gov.motion.as_ref().ok_or_else(|| invalid("no pending government proposal"))?;
        if !self.may_manage_government_motion(id, gov, officer, &motion.proposal) {
            return Err(invalid("withdrawal requires an authorized officer or vacancy proposer"));
        }
        if motion.proposer != officer && gov.cabinet().leader.as_deref() != Some(officer)
            && self.population.unit_for_person(&motion.proposer).is_some() { return Err(invalid("proposal belongs to another officer")); }
        self.regime.governance.0.get_mut(id).unwrap().motion = None;
        self.refresh_crisis_reform_choices();
        Ok(())
    }

    pub fn enact_government_change(&mut self, id: &str, actor: &str) -> io::Result<()> {
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        let motion = gov.motion.as_ref().ok_or_else(|| invalid("no pending government proposal"))?;
        if !self.may_manage_government_motion(id, gov, actor, &motion.proposal)
            && !self.may_complete_vacancy_transfer(id, gov, actor, motion) {
            return Err(invalid("enactment requires a serving officer or qualified vacancy successor"));
        }
        self.check_government_proposal(id, gov, &motion.proposal)?;
        if motion.approvals.len() <= motion.electorate.len() / 2 {
            return Err(invalid("government proposal lacks the required majority"));
        }
        let clauses = gov.clauses();
        let resulting_clauses = match motion.proposal { GovernmentProposal::Amend(article) => clauses.amended(article), _ => clauses };
        let player_loses_office = matches!(&motion.proposal, GovernmentProposal::Transfer { incoming, .. }
            if gov.cabinet().contains(&self.player) && !incoming.contains(&self.player));
        if player_loses_office { self.prepare_will_circle()?; }
        let gov = self.regime.governance.0.get_mut(id).unwrap();
        let motion = gov.motion.take().unwrap();
        gov.records.push(GovernmentRecord { minute: self.clock.snapshot().total_minutes, action: GovernmentAction::Ratified {
            motion, enacted_by: actor.to_owned(), resulting_clauses, name_before: clauses.regime_name(), name_after: resulting_clauses.regime_name(),
        } });
        if player_loses_office {
            if let Err(error) = self.inherit_after_loss() {
                let gov = self.regime.governance.0.get_mut(id).unwrap();
                if let GovernmentAction::Ratified { motion, .. } = gov.records.pop().unwrap().action { gov.motion = Some(motion); }
                return Err(error);
            }
        }
        if resulting_clauses.central != clauses.central || resulting_clauses.head != clauses.head {
            self.sync_ratified_organization_charter(id, resulting_clauses)?;
        }
        self.remember_player_office();
        self.refresh_crisis_reform_choices();
        Ok(())
    }
}

impl InitialWorld {
    /// A crisis concession enters the same constitutional procedure as any other
    /// amendment. It never manufactures votes for a cabinet or popular electorate.
    pub(in crate::formal_bootstrap) fn propose_crisis_reform(&mut self,id:&str, reference:&str)->io::Result<()> {
        let gov=self.regime_government(id).ok_or_else(||invalid("unknown reform government"))?;
        let leader=gov.cabinet().leader.clone().ok_or_else(||invalid("government has no serving leader"))?;
        let article=if gov.clauses().central!=CentralDecision::ParliamentaryMajority {
            Amendment::Central(CentralDecision::ParliamentaryMajority)
        } else if gov.clauses().local!=LocalGovernance::ElectedCouncils {
            Amendment::Local(LocalGovernance::ElectedCouncils)
        } else {return Err(invalid("parliamentary and local elections already established"));};
        self.propose_government_change(id,&leader,GovernmentProposal::Amend(article))?;
        self.regime.governance.0.get_mut(id).unwrap().motion.as_mut().unwrap().crisis_reference = Some(reference.into());
        let motion=self.regime_government(id).unwrap().motion.as_ref().unwrap();
        if motion.approvals.len()>motion.electorate.len()/2 {self.enact_government_change(id,&leader)?;}
        Ok(())
    }
}
