use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

// The simulation uses four-year terms for regularly elected heads. Vacancies can be filled immediately.
pub(super) const ELECTED_TERM: i64 = 1461 * MINUTES_PER_DAY;

#[derive(PartialEq, Eq)]
pub(super) enum Electorate { Ruler, Cabinet, Residents, WorkerDelegates }

impl Government {
    // A standing delegation does not transfer the title. At the date of
    // filing, identify the last delegation and the original holder's exit.
    pub(super) fn deputy_vacancy_at(&self, cursor: usize) -> bool {
        let cabinet = self.cabinet_after(cursor);
        let Some(deputy) = cabinet.leader.as_deref() else { return false };
        for (i, record) in self.records[..cursor].iter().enumerate().rev() {
            match &record.action {
                GovernmentAction::HeadSuccession { remaining, relinquished } => {
                    return remaining.leader.as_deref() == Some(deputy)
                        && (relinquished.is_some() || self.cabinet_after(i).leader.as_deref()
                            .is_some_and(|former| former != deputy && !cabinet.contains(former)));
                }
                GovernmentAction::Ratified { motion, .. }
                    if matches!(motion.proposal, GovernmentProposal::Transfer { .. }) => return false,
                _ => (),
            }
        }
        false
    }
}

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
    pub(super) fn eligible_resident(&self, government: &str, cabinet: &Cabinet, person: &str) -> bool {
        let Some(unit) = self.population.unit_for_person(person) else { return false };
        if !self.person_age_years(person).is_ok_and(|age| age >= 18) { return false; }
        if cabinet.contains(person) { return true; }
        // A rival's electorate is drawn from the districts under its actual control.
        // Check geography first. Most people on the common roll live elsewhere.
        let place = self.person_home(person);
        if let Some(district) = place.and_then(|id| self.administrative_opening.places.get(id))
            .and_then(|id| self.administration().get(*id)).and_then(|row| row.controlling_government_org_id.as_deref()) {
            return district == government && self.regime_office_for(person).is_none();
        }
        let polity = self.political_organization(government).and_then(|org| org.opening_polity_id.as_deref())
            .and_then(|id| id.strip_prefix("state:"));
        polity.is_some_and(|id| self.sources.polity_population_bindings().get(id)
            .is_some_and(|parent| parent == unit || self.population.parent_unit(unit) == Some(parent.as_str())))
            && self.regime_office_for(person).is_none()
    }

    fn current_franchise(&self, cabinet: &Cabinet, clauses: GovernanceClauses, proposal: &GovernmentProposal) -> Electorate {
        proposal.vacancy_electorate(clauses,
            cabinet.leader.as_ref().is_some_and(|p| self.population.unit_for_person(p).is_some()),
            cabinet.members().any(|p| self.population.unit_for_person(p).is_some()))
    }

    fn resident_vote(&self, id: &str, cabinet: &Cabinet, franchise: &Electorate, person: &str) -> bool {
        matches!(franchise, Electorate::Residents | Electorate::WorkerDelegates)
            && self.eligible_resident(id, cabinet, person)
            && (*franchise == Electorate::Residents || self.service.named_target(person).is_some()
                || self.work.contract(&self.work_opening, person).is_some())
    }

    // The original roll bounds admission. Check a single signer's present
    // qualification without rebuilding a country's roll for every ballot.
    pub(super) fn may_cast_constitution(&self, id: &str, gov: &Government, motion: &GovernmentMotion, voter: &str) -> bool {
        if !motion.electorate.contains(voter) || !self.personal_signature_available(voter) { return false; }
        let cabinet = gov.cabinet();
        let franchise = self.current_franchise(cabinet, gov.clauses(), &motion.proposal);
        if franchise == Electorate::Ruler {
            return cabinet.leader.as_deref() == Some(voter) && self.cabinet_age_qualified(id, voter)
                && self.government_signatory(id, voter);
        }
        if cabinet.contains(voter) { return self.cabinet_age_qualified(id, voter); }
        self.resident_vote(id, cabinet, &franchise, voter)
    }

    pub(super) fn government_electorate(&self, id: &str, cabinet: &Cabinet, clauses: GovernanceClauses, proposal: &GovernmentProposal) -> BTreeSet<String> {
        let franchise = self.current_franchise(cabinet, clauses, proposal);
        if franchise == Electorate::Ruler {
            return cabinet.leader.iter().filter(|p| self.government_signatory(id, p)).cloned().collect();
        }
        let mut electorate: BTreeSet<_> = cabinet.members()
            .filter(|p| self.population.unit_for_person(p).is_some() && self.cabinet_age_qualified(id, p))
            .map(str::to_owned).collect();
        if franchise == Electorate::Cabinet { return electorate; }
        electorate.extend(self.named_people().filter(|person| !cabinet.contains(person)
                && self.resident_vote(id, cabinet, &franchise, person))
            .map(str::to_owned));
        electorate
    }

    pub(super) fn may_manage_government_motion(&self, id: &str, gov: &Government, actor: &str, proposal: &GovernmentProposal) -> bool {
        if self.political_successor(id).is_some() || !self.personal_signature_available(actor)
            || !self.cabinet_age_qualified(id, actor) { return false; }
        if self.regime_office_for(actor) == Some(id) { return true; }
        // Only an eligible incoming head may initiate or execute a constitutional
        // transfer after every incumbent is gone. This never authorizes amendments.
        !gov.cabinet().members().any(|person| self.population.unit_for_person(person).is_some())
            && matches!(proposal, GovernmentProposal::Transfer { path, incoming }
                if gov.clauses().permits_transfer(*path) && incoming.leader.as_deref() == Some(actor))
            && self.eligible_resident(id, gov.cabinet(), actor)
            && self.government_electorate(id, gov.cabinet(), gov.clauses(), proposal).contains(actor)
    }

    pub(super) fn may_complete_vacancy_transfer(&self, id: &str, gov: &Government, actor: &str, motion: &GovernmentMotion) -> bool {
        self.political_successor(id).is_none()
            && self.personal_signature_available(actor)
            && !gov.cabinet().leader.as_ref().is_some_and(|person| self.population.unit_for_person(person).is_some())
            && self.population.known_dead(&motion.proposer)
            && motion.approvals.len() > motion.electorate.len() / 2
            && matches!(&motion.proposal, GovernmentProposal::Transfer { incoming, .. }
                if incoming.leader.as_deref() == Some(actor))
            && self.eligible_resident(id, gov.cabinet(), actor)
    }

    // A deputy may retain the cabinet signature after the elected office
    // falls vacant. Only a titular mandate protects an unexpired term.
    pub(super) fn executive_vacant(&self, id: &str, gov: &Government) -> bool {
        gov.regency.is_none() && self.org_registry.reporting_row(id)
            .and_then(|row| self.org_registry.office(row.id()))
            .map_or_else(|| gov.cabinet().leader.as_deref().is_none_or(|p|
                self.population.unit_for_person(p).is_none()), |seat| seat.incumbent.is_none())
    }

    pub(super) fn check_government_proposal(&self, id: &str, gov: &Government, proposal: &GovernmentProposal) -> io::Result<()> {
        match proposal {
            GovernmentProposal::Amend(amendment) if gov.clauses() == gov.clauses().amended(*amendment) =>
                Err(invalid("amendment must change one article")),
            GovernmentProposal::Transfer { path, incoming } => {
                if !gov.clauses().permits_transfer(*path)
                    || *path == PowerTransfer::RoyalAppointment && gov.cabinet().leader.is_none()
                        && !gov.motion.as_ref().is_some_and(GovernmentMotion::carried)
                        && !self.vacant_royal_ministry(id, gov)
                    || incoming.leader.as_deref().is_none_or(|p| !self.personal_signature_available(p)) || !incoming.valid()
                    || incoming == gov.cabinet() && *path != PowerTransfer::Election
                        && !(*path == PowerTransfer::CommitteeSelection && self.executive_vacant(id, gov)
                            && gov.deputy_vacancy_at(gov.records.len()))
                    || incoming.members().any(|person| !self.eligible_resident(id, gov.cabinet(), person)
                        && !(gov.cabinet().contains(person) && incoming.ministers.contains(person)
                            && self.population.unit_for_person(person).is_some())) {
                    return Err(invalid("transfer or nominees do not qualify under the articles in force"));
                }
                if *path == PowerTransfer::Election
                    && gov.elected_since().is_some_and(|since|
                        self.clock.snapshot().total_minutes - since < ELECTED_TERM) {
                    return Err(invalid("the incumbent's elected term has not expired"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn propose_government_change(&mut self, id: &str, actor: &str, proposal: GovernmentProposal) -> io::Result<()> {
        let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        if !self.may_manage_government_motion(id, gov, actor, &proposal) {
            return Err(invalid("无权递交宪制提案，可寻求派系背书"));
        }
        let slot = self.sponsoring_caucus(&key, actor, &proposal)
            .ok_or_else(|| invalid("没有派系接受该提议"))?;
        self.file_constitution(&key, slot, actor, Some(actor.into()), proposal)
    }

    pub(in crate::formal_bootstrap) fn autonomous_reform(&mut self, id: &str, article: Amendment) -> io::Result<()> {
        let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
        let proposal = GovernmentProposal::Amend(article);
        let Some(gov) = self.regime_government(id) else { return Ok(()) };
        if gov.motion.is_some() || gov.deferred_succession || gov.clauses() == gov.clauses().amended(article)
            || self.political_successor(id).is_some() || self.org_registry.live(&key).is_err() { return Ok(()); }
        if self.government_electorate(id, gov.cabinet(), gov.clauses(), &proposal).is_empty()
            && (gov.cabinet().members().next().is_some() || proposal.electorate_under(gov.clauses()) == Electorate::Ruler) {
            return Ok(());
        }
        let weights = self.support_weights(&key);
        if let Some(slot) = (0..weights.len()).filter(|&s| self.caucus_accepts(&key,s,&proposal)
            && !self.represents_faction(&key,s,&self.player)).max_by_key(|&s| weights[s]) {
            self.file_constitution(&key, slot, id, None, proposal)?;
        }
        Ok(())
    }

    pub fn vote_government_change(&mut self, id: &str, voter: &str, approve: bool) -> io::Result<()> {
        use crate::formal_bootstrap::{market_party::OrgId, council::Ballot};
        self.cast_constitution(&OrgId::new(id)?, 0, voter, if approve { Ballot::Support } else { Ballot::Oppose })
    }

    pub fn withdraw_government_change(&mut self, id: &str, officer: &str) -> io::Result<()> {
        self.withdraw_constitution(id, 0, officer)
    }

    pub(super) fn withdraw_constitution(&mut self, id: &str, index: usize, actor: &str) -> io::Result<()> {
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        let head = gov.motion.as_ref().ok_or_else(|| invalid("no pending government proposal"))?;
        let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
        let motion = head.alternatives().nth(index).ok_or_else(|| invalid("没有待决提案"))?;
        if !self.personal_signature_available(actor) || !head.drafting(self.clock.snapshot().total_minutes)
            || !motion.sponsor.is_some_and(|s| self.represents_faction(&key, s, actor)) {
            return Err(invalid("须由发起派系代表在起草期撤案"));
        }
        let gov = self.regime.governance.0.get_mut(id).unwrap();
        let head = gov.motion.as_mut().unwrap();
        let alternatives = &mut head.session.as_mut().unwrap().alternatives;
        if index > 0 {
            alternatives.remove(index - 1);
        } else if alternatives.is_empty() {
            gov.end_session("提案派系已撤案");
        } else {
            let mut next = alternatives.remove(0);
            next.session.as_mut().unwrap().alternatives = std::mem::take(alternatives);
            gov.motion = Some(next);
        }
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
        self.apply_carried_change(id, actor)
    }

    pub(super) fn apply_carried_change(&mut self, id: &str, actor: &str) -> io::Result<()> {
        let gov = self.regime.governance.0.get(id).ok_or_else(|| invalid("unknown government"))?;
        let motion = gov.motion.as_ref().ok_or_else(|| invalid("no pending government proposal"))?;
        let now = self.clock.snapshot().total_minutes;
        if !motion.carried() || now < motion.automatic_minute() || motion.session.is_some() && now > motion.deadline() {
            return Err(invalid("尚未形成生效决定，或不在执行期"));
        }
        let collective = motion.collective() && matches!(motion.proposal, GovernmentProposal::Transfer { .. });
        if !collective { self.check_government_proposal(id, gov, &motion.proposal)?; }
        let election = collective.then_some(motion.sponsor).flatten();
        let clauses = gov.clauses();
        let transfers = matches!(&motion.proposal, GovernmentProposal::Transfer { .. });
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
        let ends_regency = (transfers || resulting_clauses.head != HeadOfState::Hereditary)
            && self.regime.governance.0.get_mut(id).unwrap().regency.take().is_some();
        if resulting_clauses.head == HeadOfState::PeriodicallyElected && clauses.head != resulting_clauses.head {
            // Publication creates the obligation to elect. The existing
            // signature continues in the interim, including a former regent.
            let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            self.initialize_organization_office(id);
            if let Some(office) = self.org_registry.offices.0.get_mut(&key) {
                let caretaker = office.mandate().cloned();
                office.vacate(self.clock.current_day());
                office.acting = caretaker;
            }
            self.regime.governance.0.get_mut(id).unwrap().deferred_succession = true;
        } else if let Some(slot) = election {
            let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            self.initialize_organization_office(id);
            if let Some(office) = self.org_registry.offices.0.get_mut(&key) {
                office.install(crate::org_core::Principal::Faction(slot), self.clock.current_day());
            }
        } else if transfers || ends_regency { self.sync_cabinet_office(id); }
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
        if gov.motion.is_some() { return Err(invalid("已有宪制议程")); }
        let article=if gov.clauses().central!=CentralDecision::ParliamentaryMajority {
            Amendment::Central(CentralDecision::ParliamentaryMajority)
        } else if gov.clauses().local!=LocalGovernance::ElectedCouncils {
            Amendment::Local(LocalGovernance::ElectedCouncils)
        } else {return Err(invalid("parliamentary and local elections already established"));};
        self.autonomous_reform(id,article)?;
        let motion = self.regime.governance.0.get_mut(id).and_then(|gov| gov.motion.as_mut())
            .ok_or_else(|| invalid("危机改革未取得派系背书或缺少法定选民"))?;
        motion.crisis_reference = Some(reference.into());
        Ok(())
    }
}

impl InitialWorld {
    // A budget delegation uses the current local-government franchise,
    // without introducing a constitutional amendment or a new cabinet.
    pub(in crate::formal_bootstrap) fn budget_resident_franchise(&self,id:&str)->bool {
        self.regime_government(id).is_some_and(|g|{
            let law=g.clauses();
            law.local==LocalGovernance::ElectedCouncils &&
                GovernmentProposal::Amend(Amendment::Local(law.local)).electorate_under(law)==Electorate::Residents
        })
    }
    pub(in crate::formal_bootstrap) fn budget_resident(&self,id:&str,p:&str)->Option<bool>{
        let g=self.regime_government(id)?;
        let cabinet=g.cabinet();
        let officer=cabinet.contains(p);
        (self.personal_signature_available(p) && if officer {
            self.population.unit_for_person(p).is_some() && self.cabinet_age_qualified(id,p)
        }else{self.resident_vote(id,cabinet,&Electorate::Residents,p)}).then_some(officer)
    }
}
