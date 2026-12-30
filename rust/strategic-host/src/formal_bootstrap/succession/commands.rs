use super::*;
use crate::formal_bootstrap::council::Measure;

impl InitialWorld {
    pub fn can_propose_appointment(&self, id: &OrgId) -> bool {
        self.org_registry.live(id).is_ok_and(|row| self.office_active(row)
            && !row.kind().is_government() && row.kind() != Kind::MilitaryUnit
            && row.status() == Status::Active && matches!(row.charter().succession,
                Succession::Appointment | Succession::Election))
    }

    pub(in crate::formal_bootstrap) fn appointment_pending(&self, id: &OrgId) -> bool {
        self.organization_motions(id).iter().any(|m|
            !m.stage.finished() && matches!(m.measure, Measure::Appoint(_) | Measure::FillDesignation { .. }))
    }

    pub(super) fn binding_appointment(&self, id: &OrgId) -> bool {
        self.organization_motions(id).iter().any(|m|
            m.stage.binding() && matches!(m.measure, Measure::Appoint(_) | Measure::FillDesignation { .. }))
    }

    // A named deputy cannot relinquish the incumbent's right to return.
    // Even a suspended designation stays reserved until the regular lapse
    // rules have cleared it. Bind a replacement to this vacancy only.
    pub(in crate::formal_bootstrap) fn designation_vacancy(&self, row: &Org) -> Option<i64> {
        if row.charter().succession != Succession::Designation || row.kind().is_government()
            || row.kind() == Kind::MilitaryUnit || row.status() != Status::Active
            || !self.office_active(row) { return None; }
        let office = self.org_registry.office(row.id())?;
        (office.incumbent.is_none() && office.designated.is_none()).then_some(office.since_day)
    }

    pub(in crate::formal_bootstrap) fn check_designation_replacement(
        &self, row: &Org, nominee: &Principal, vacancy_day: i64,
    ) -> io::Result<()> {
        if self.designation_vacancy(row) != Some(vacancy_day)
            || self.org_registry.office(row.id()).is_some_and(|o| o.predecessor.as_ref() == Some(nominee))
            || !self.valid_office_candidate(row.id(), nominee) {
            return Err(invalid("原空缺已结束、另有指定继任人或候选资格不符"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn fill_designation(
        &mut self, id: &OrgId, nominee: Principal, vacancy_day: i64,
    ) -> io::Result<()> {
        self.check_designation_replacement(self.org_registry.live(id)?, &nominee, vacancy_day)?;
        let mut office = self.org_registry.office(id).unwrap().clone();
        office.install(nominee, self.clock.current_day());
        self.commit_office(id, office)
    }

    // Direct appointment requires a real appointment mandate. A director with
    // only operational powers cannot dispose of the office or an owner's capital.
    fn player_appoints(&self, row: &Org, office: &Office) -> bool {
        if row.charter().succession != Succession::Appointment
            || !self.can_propose_appointment(row.id()) || self.appointment_pending(row.id()) {
            return false;
        }
        if let Some(parent) = row.parent() {
            return row.can_direct(SuperiorRight::Personnel)
                && self.organization_operating(parent.as_str())
                && !self.org_registry.office_is_acting(parent)
                && self.org_registry.office_held_by(parent, &self.player)
                && self.org_registry.office_control(parent) > 0;
        }
        let id = row.id().as_str();
        match row.charter().power {
            Power::Capital => {
                if self.enterprise_equity(id).is_some() || self.par_register(id).is_some() {
                    return self.capital_majority(row.id(), &Principal::Person(self.player.clone()));
                }
                match row.owner() {
                    Owner::Person(owner) => return self.estate_owner(owner) == self.player,
                    Owner::Organization(_) | Owner::Parent { .. } => return false,
                    Owner::Independent => (),
                }
                self.organization(id).is_some_and(|org|
                    self.has_partnership(org) || org.principal().is_some_and(|p| self.estate_owner(p) == self.player
                        && self.registered_site_owner(org, p)))
            }
            Power::Command => !self.org_registry.office_is_acting(row.id())
                && self.org_registry.office_held_by(row.id(), &self.player)
                && office.incumbent.is_some() && self.org_registry.office_control(row.id()) > 0,
            Power::Members => false,
        }
    }

    pub fn office_options(&self, id: &OrgId) -> Vec<OfficeCommand> {
        let Ok(row) = self.org_registry.live(id) else { return vec![] };
        let Some(office) = self.org_registry.office(id) else { return vec![] };
        if !self.personal_signature_available(&self.player) || !self.office_active(row) || row.kind() == Kind::MilitaryUnit
            || row.status() != Status::Active
            || self.regime_government(id.as_str()).is_some_and(|gov| gov.motion.is_some()) {
            return vec![];
        }
        let player = Principal::Person(self.player.clone());
        let titular = office.incumbent.as_ref() == Some(&player);
        if self.under_regency(id.as_str(), &self.player) { return vec![]; }
        // A chair speaks for a bloc holding this specific seat. This is
        // not personal tenure or a mandate to delegate or resign for it.
        if row.charter().succession == Succession::Designation && !row.kind().is_government()
            && office.acting.is_none() && self.org_registry.office_control(id) > 0
            && !self.appointment_pending(id)
            && matches!(&office.incumbent, Some(Principal::Faction(slot))
                if row.factions().get(*slot).is_some_and(|f| f.control.get() > 0)
                    && self.faction_chair(id, *slot) == Some(self.player.as_str())) {
            return self.office_candidates(id).into_iter().filter(|person|
                office.incumbent.as_ref() != Some(person) && office.designated.as_ref() != Some(person))
                .map(OfficeCommand::Designate).collect();
        }
        let appoints = self.player_appoints(row, office);
        if !titular && !appoints && office.acting.as_ref() != Some(&player) { return vec![]; }
        let mut options = Vec::new();
        if titular || office.acting.as_ref() == Some(&player) {
            options.push(OfficeCommand::Resign);
        }
        if titular && office.acting.is_some() { options.push(OfficeCommand::Resume); }
        if appoints && office.incumbent.is_some() && !titular { options.push(OfficeCommand::Dismiss); }
        let directs = titular && office.acting.is_none() && self.org_registry.office_control(id) > 0
            && !self.appointment_pending(id);
        if !directs && !appoints { return options; }
        for person in self.office_candidates(id) {
            if office.incumbent.as_ref() == Some(&person) { continue; }
            if appoints { options.push(OfficeCommand::Appoint(person.clone())); }
            if directs {
                if row.charter().succession == Succession::Designation
                    && office.designated.as_ref() != Some(&person) {
                    options.push(OfficeCommand::Designate(person.clone()));
                }
                options.push(OfficeCommand::Delegate(person));
            }
        }
        options
    }

    pub fn issue_office_command(&mut self, id: &OrgId, command: OfficeCommand) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.office_options(id).contains(&command) {
            return Err(invalid("任职、章程或候选资格不符"));
        }
        let mut office = self.org_registry.office(id).unwrap().clone();
        let day = self.clock.current_day();
        match command {
            OfficeCommand::Resign if matches!(&office.acting, Some(Principal::Person(p)) if p == &self.player) => {
                office.acting = self.caretaker_for_regency(id);
            }
            OfficeCommand::Resign | OfficeCommand::Dismiss => {
                office.vacate(day);
                if command == OfficeCommand::Dismiss { office.acting = None; }
            }
            OfficeCommand::Appoint(holder) => office.install(holder, day),
            OfficeCommand::Designate(person) => office.designated = Some(person),
            OfficeCommand::Delegate(proxy) => office.acting = Some(proxy),
            OfficeCommand::Resume => office.acting = None,
        }
        self.commit_office(id, office)
    }

    /// Only the already ratified decision executor uses this route. Recheck
    /// that the nominee and office still exist, never re-run the vote.
    pub(in crate::formal_bootstrap) fn execute_appointment(&mut self, id: &OrgId, nominee: Principal) -> io::Result<()> {
        let row = self.org_registry.live(id)?;
        // Only the voted mandate reaches this entry. An intervening change
        // of influence cannot turn the personnel roll into a second vote.
        if !self.can_propose_appointment(id) || !self.valid_office_candidate(id, &nominee) {
            return Err(invalid("该职务或候选人已不具备履职条件"));
        }
        if self.org_registry.office(id).is_some_and(|o| o.incumbent.as_ref() == Some(&nominee)) {
            return Ok(());
        }
        let mut office = self.org_registry.office(id).cloned().unwrap_or_else(|| self.origin_office(row));
        office.install(nominee, self.clock.current_day());
        self.commit_office(id, office)
    }

    pub(in crate::formal_bootstrap) fn record_capital_appointment(&mut self, id: &str, person: &str) {
        let Ok(key) = OrgId::new(id) else { return };
        if self.appointment_pending(&key) || !self.person_age_years(person).is_ok_and(|age| age >= 18)
            || (self.enterprise_equity(id).is_some() || self.par_register(id).is_some())
                && !self.capital_majority(&key, &Principal::Person(person.to_owned())) {
            return;
        }
        if self.org_registry.live(&key).is_ok_and(|r| r.charter().power == Power::Capital
            && r.charter().succession == Succession::Appointment && !r.can_direct(SuperiorRight::Personnel)) {
            self.record_existing_officer(id, person);
        } else if let Some(office) = self.org_registry.offices.0.get_mut(&key) {
            // A purchase transfers the shares, never an elected office.
            office.overridden = true;
        }
    }

    pub(in crate::formal_bootstrap) fn commit_office(&mut self, id: &OrgId, mut office: Office) -> io::Result<()> {
        office.custody = self.office_custody(self.org_registry.live(id)?, &office);
        let named = match office.mandate() {
            Some(Principal::Person(p)) => Some(p.clone()),
            _ => None,
        };
        if self.regime_government(id.as_str()).is_some() {
            // A titular resignation can leave the deputy signing the same
            // instruments. Retain that loss of title in the government record.
            let relinquished = self.org_registry.office(id).and_then(|old| match &old.incumbent {
                Some(Principal::Person(person)) if office.incumbent.is_none() && named.is_some()
                    && office.acting == old.acting => Some(person.clone()),
                _ => None,
            });
            self.record_head_succession(id.as_str(), named.clone(), relinquished)?;
        }
        if let Some(chapter) = self.civic_chapter_mut(id.as_str()) {
            if named.as_ref().is_some_and(|p| !chapter.members.contains(p)) {
                return Err(invalid("代理人或负责人已退出支部"));
            }
            // Membership elections track the titular coordinator. A deputy's
            // departure must restore that title without triggering an election.
            if let Some(Principal::Person(p)) = &office.incumbent {
                chapter.coordinator.clone_from(p);
            }
        }
        if self.org_registry.office_person(id) != named.as_deref() {
            self.character_engine.pool.active.remove(id.as_str());
        }
        self.org_registry.offices.0.insert(id.clone(), office);
        self.sync_referral_authority(id.as_str());
        Ok(())
    }
}
