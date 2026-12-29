//! Bind the office to existing appointments. No character is created to fill
//! a vacancy. Factions can exercise the office collectively.
use super::{market_party::OrgId, organization_registration::OrganizationRole, InitialWorld};
use crate::{
    formal_save::invalid,
    org_core::{
        election_winner, Custody, Kind, Leader, Office, OfficeCommand, Org, Owner, Power, Principal,
        Status, Succession, SuperiorRight,
    },
};
use std::{collections::BTreeSet, io};

mod advance;
mod commands;
#[cfg(test)]
mod tests;

impl InitialWorld {
    pub(super) fn in_custody(&self, person: &str) -> bool {
        self.service.field_duty(person).is_some_and(|d|
            d.condition == crate::formal_service::DutyCondition::Captured)
    }

    pub(crate) fn personal_signature_available(&self, person: &str) -> bool {
        self.population.unit_for_person(person).is_some() && !self.in_custody(person)
    }

    // Keep the registered delegation and title intact. A serving deputy
    // takes precedence, even if the titular officer has been captured.
    fn office_custody(&self, row: &Org, office: &Office) -> Option<Box<Custody>> {
        let mut persons = office.incumbent.iter().chain(&office.acting).filter_map(|p| match p {
            Principal::Person(name) if self.in_custody(name) => Some(name.clone()),
            _ => None,
        }).peekable();
        persons.peek()?;
        Some(Box::new(Custody { persons: persons.collect(), caretaker: self.interim_officer(row) }))
    }

    pub(super) fn refresh_custody_offices(&mut self) {
        let changes: Vec<_> = self.org_registry.offices.0.iter().filter_map(|(id, office)| {
            let row = self.org_registry.live(id).ok()?;
            let custody = self.office_custody(row, office);
            (office.custody != custody).then(|| (id.clone(), custody))
        }).collect();
        for (id, custody) in changes {
            let office = self.org_registry.offices.0.get_mut(&id).unwrap();
            let formerly = office.effective().cloned();
            office.custody = custody;
            if formerly.as_ref() != office.effective() {
                self.character_engine.pool.active.remove(id.as_str());
                self.sync_referral_authority(id.as_str());
            }
        }
    }

    fn office_active(&self, row: &Org) -> bool {
        self.convened(row) && (row.kind() != Kind::Enterprise ||
            self.organization_operating(row.id().as_str()))
    }

    fn recorded_officer<'a>(&'a self, row: &'a Org) -> Option<&'a str> {
        let id = row.id().as_str();
        if row.kind().is_government() {
            return self.government_cabinet(id)?.leader.as_deref();
        }
        if row.kind() == Kind::MilitaryUnit {
            return match row.executive()? {
                Leader::Player if self.service.serving_in(id) == Some(self.player.as_str())
                    && self.player_field_duty().is_some_and(|d| d.commanding) => Some(&self.player),
                Leader::Historical { person, .. } => Some(person),
                _ => None,
            };
        }
        if let Some(eq) = self.enterprise_equity(id) {
            return (eq.shares.get(&eq.manager).copied().unwrap_or(0) > 5_000
                && self.capital_majority(row.id(), &Principal::Person(eq.manager.clone()))
                && row.charter().power == Power::Capital
                && row.charter().succession == Succession::Appointment
                && !row.can_direct(SuperiorRight::Personnel)).then_some(eq.manager.as_str());
        }
        if let Some(person) = self.registered_civic_leader(id) { return Some(person); }
        let org = self.organization(id)?;
        if let Some(firm) = org.firm.as_deref() {
            if let Some(payer) = self.ledger.payment_party(&format!("partnership:{id}"), true) {
                return Some(self.estate_owner(payer));
            }
            if let Some(person) = self.work.merchant_manager(firm)
                .filter(|p| self.organization_role(org, p) == Some(OrganizationRole::Manager)) {
                return Some(person);
            }
        }
        let person = self.estate_owner(org.principal()?);
        matches!(self.organization_role(org, person), Some(OrganizationRole::Owner |
            OrganizationRole::Manager | OrganizationRole::Coordinator | OrganizationRole::Officeholder))
            .then_some(person)
    }

    fn origin_office(&self, row: &Org) -> Office {
        if let Some(chamber) = self.chamber(row.id().as_str()) {
            if let Ok(founder) = OrgId::new(&chamber.founder) {
                if chamber.members().any(|m| m == founder.as_str()) && self.organization_operating(founder.as_str()) {
                    return Office::initial(Some(Principal::Organization(founder)), self.clock.current_day());
                }
            }
        }
        let person = self.recorded_officer(row)
            .filter(|p| self.population.unit_for_person(p).is_some())
            .filter(|p| row.kind() != Kind::Enterprise || self.person_age_years(p).is_ok_and(|age| age >= 18));
        // Only the cabinet or signed chapter roll can provide a titular
        // head. Without one, the organization may act in the interim.
        let principal = person.map(|p| Principal::Person(p.into())).or_else(|| {
            (!row.kind().is_government() && self.civic_chapter(row.id().as_str()).is_none())
                .then(|| Principal::Faction(row.ruling_faction()))
        });
        let mut seat = Office::initial(principal, self.clock.current_day());
        if seat.incumbent.is_none() {
            seat.acting = Some(Principal::Faction(row.ruling_faction()));
        }
        seat.custody = self.office_custody(row, &seat);
        seat
    }

    pub(super) fn initialize_organization_office(&mut self, raw: &str) {
        let Ok(id) = OrgId::new(raw) else { return };
        if self.org_registry.office_registered(&id) { return; }
        let Ok(row) = self.org_registry.live(&id) else { return };
        if !self.office_active(row) { return; }
        let office = self.origin_office(row);
        self.org_registry.offices.0.insert(id, office);
    }

    pub(super) fn release_departed_officers(&mut self, raw: &str) {
        let Ok(id) = OrgId::new(raw) else { return };
        let Ok(row) = self.org_registry.live(&id) else { return };
        let Some(office) = self.org_registry.office(&id) else { return };
        let lost = |p: &Option<Principal>| p.as_ref().is_some_and(|p| !self.office_eligible(row, p));
        let (titular, deputy, nominee) = (lost(&office.incumbent), lost(&office.acting), lost(&office.designated));
        if !(titular || deputy || nominee) { return; }
        let office = self.org_registry.offices.0.get_mut(&id).unwrap();
        if titular { office.vacate(self.clock.current_day()); }
        if deputy { office.acting = None; }
        if nominee { office.designated = None; }
        self.sync_referral_authority(raw);
    }

    /// The same pass imports older saves without reappointing a former
    /// manager over a subsequent vote, resignation, vacancy or delegation.
    pub(super) fn initialize_offices(&mut self) -> io::Result<()> {
        // A restored civil war may predate the registration of a rival
        // cabinet as a separate organization. Its own articles govern it.
        let founded = self.government_roster().filter(|government|
            government.opening_polity_id.is_none()).filter_map(|government| {
            let key = &government.identity.id;
            let gov = self.regime_government(key)?;
            let id = OrgId::new(key).ok()?;
            (self.org_registry.get(&id).is_err() && self.political_successor(key).is_none())
                .then(|| (key.clone(), gov.clauses()))
        }).collect::<Vec<_>>();
        for (key, clauses) in founded { self.sync_ratified_organization_charter(&key, clauses)?; }
        // Older books could turn an estate payment directly into an
        // appointment. Preserve the shares and the original vacancy.
        let mut invalid_titles = Vec::new();
        let additions: Vec<_> = self.org_registry.iter()
            .filter(|row| {
                if let Some(seat) = self.org_registry.offices.0.get(row.id()) {
                    if row.kind() == Kind::Enterprise && !seat.overridden
                        && matches!((&seat.predecessor, &seat.incumbent),
                            (Some(Principal::Person(old)), Some(Principal::Person(heir)))
                            if self.population.known_dead(old) && self.estate_owner(old) == heir.as_str()
                                && self.person_age_years(heir).is_ok_and(|age| age < 18)) {
                        invalid_titles.push(row.id().clone());
                    }
                    return false;
                }
                self.office_active(row)
            })
            .map(|row| (row.id().clone(), self.origin_office(row)))
            .collect();
        self.org_registry.offices.0.extend(additions);
        for id in invalid_titles {
            let seat = self.org_registry.offices.0.get_mut(&id).unwrap();
            seat.incumbent = None;
            seat.overridden = true;
            self.sync_referral_authority(id.as_str());
        }
        if self.service.duties.values().any(|d| d.condition == crate::formal_service::DutyCondition::Captured) {
            self.refresh_custody_offices();
        }
        Ok(())
    }

    pub(super) fn record_existing_officer(&mut self, organization: &str, person: &str) {
        let Ok(id) = OrgId::new(organization) else { return };
        let Ok(row) = self.org_registry.live(&id) else { return };
        if !self.office_active(row) || self.population.unit_for_person(person).is_none()
            || row.kind() == Kind::Enterprise && !self.person_age_years(person).is_ok_and(|age| age >= 18) {
            return;
        }
        let day = self.clock.current_day();
        let office = self.org_registry.offices.0.entry(id).or_insert_with(|| Office::initial(None, day));
        office.install(Principal::Person(person.to_owned()), day);
        office.overridden = false;
        if self.in_custody(person) { self.refresh_custody_offices(); }
        self.sync_referral_authority(organization);
    }

    pub(super) fn release_organization_officer(&mut self, organization: &str, person: &str) {
        let Ok(id) = OrgId::new(organization) else { return };
        if let Some(office) = self.org_registry.offices.0.get_mut(&id) {
            let prior = office.effective().cloned();
            office.remove_person(person, self.clock.current_day());
            if prior.as_ref() != office.effective() { self.sync_referral_authority(organization); }
        }
    }

    /// Losing a job does not remove an independent share title, office of
    /// state or membership. Test only appointments that can depend on it.
    pub(super) fn release_ended_employment_offices(&mut self, person: &str) {
        let holder = Principal::Person(person.to_owned());
        let lost: Vec<_> = self.org_registry.offices.0.iter().filter_map(|(id, office)| {
            if ![&office.incumbent, &office.acting, &office.designated].iter()
                .any(|p| p.as_ref() == Some(&holder)) { return None; }
            let row = self.org_registry.live(id).ok()?;
            (row.kind() == Kind::Enterprise && !self.office_eligible(row, &holder)).then(|| id.clone())
        }).collect();
        for id in lost {
            self.release_organization_officer(id.as_str(), person);
            self.leave_organization_factions(id.as_str(), person);
        }
    }

    /// Some existing capital contracts carry an express operating appointment.
    /// Its beneficiary must actually receive that contract. Civil, military,
    /// elective and designated offices never follow a private estate.
    pub(super) fn vest_operating_appointments(&mut self, previous: &str) {
        let recipient = self.estate_owner(previous);
        if self.population.unit_for_person(recipient).is_none()
            || !self.person_age_years(recipient).is_ok_and(|age| age >= 18) { return; }
        let affected: Vec<_> = self.org_registry.offices.0.iter().filter_map(|(id, office)| {
            if office.incumbent.is_some() || office.acting.is_some()
                || !matches!(&office.predecessor, Some(Principal::Person(p)) if p == previous) { return None; }
            let row = self.org_registry.live(id).ok()?;
            // Only the paid shop partnership conveys an express operating
            // contract. An equity register or private will conveys title;
            // the capital constituency still has to fill a vacant seat.
            (row.kind() == Kind::Enterprise && row.charter().power == Power::Capital
                && row.charter().succession == Succession::Appointment
                && !row.can_direct(SuperiorRight::Personnel) && !self.appointment_pending(id)
                && self.enterprise_equity(id.as_str()).is_none()
                && self.ledger.payment_party(&format!("partnership:{}", id.as_str()), true)
                    .is_some_and(|payer| self.estate_owner(payer) == recipient)
                && self.organization(id.as_str()).is_some_and(|org|
                    self.organization_role(org, recipient) == Some(OrganizationRole::Manager)))
                .then(|| id.clone())
        }).collect();
        let person = recipient.to_owned();
        for id in affected { self.record_existing_officer(id.as_str(), &person); }
    }

    pub(super) fn sync_cabinet_office(&mut self, organization: &str) {
        let Ok(id) = OrgId::new(organization) else { return };
        let Some(cabinet) = self.government_cabinet(organization) else { return };
        if let Some(person) = cabinet.leader.clone() {
            self.record_existing_officer(organization, &person);
        } else if let Some(office) = self.org_registry.offices.0.get_mut(&id) {
            office.vacate(self.clock.current_day());
            office.acting = None;
        }
    }

    // An independent enterprise may elect or appoint an institutional
    // controlling shareholder. No reporting line or personal signature
    // follows from the shares. Trace both title and mandates to exclude
    // an indirect appointment by the very company being governed.
    fn corporate_title(&self, row: &Org, owner: &OrgId) -> bool {
        let raw = row.id().as_str();
        if row.kind() != Kind::Enterprise || row.charter().power != Power::Capital
            || !matches!(row.charter().succession, Succession::Election | Succession::Appointment)
            || row.parent().is_some() || row.ended_affiliation().is_some()
            || row.id() == owner
            || !self.capital_majority(row.id(), &Principal::Organization(owner.clone())) {
            return false;
        }
        // A treasury link on its own records fiscal administration. Require
        // an actual share register, title, or succession to a paid concern.
        if self.enterprise_equity(raw).is_none()
            && self.organization_capital(owner.as_str(), raw) == 0
            && !matches!(row.owner(), Owner::Organization(o) if o == owner)
            && !matches!(row.owner(), Owner::Person(p) if self.estate_owner(p) == owner.as_str())
            && !self.ledger.payment_party(&format!("partnership:{raw}"), true)
                .is_some_and(|p| self.estate_owner(p) == owner.as_str())
            && !self.organization(raw).is_some_and(|org| org.principal().is_some_and(|p|
                self.registered_site_owner(org, p) && self.estate_owner(p) == owner.as_str())) {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut pending = vec![owner.clone()];
        while let Some(key) = pending.pop() {
            if key == *row.id() { return false; }
            if !seen.insert(key.clone()) { continue; }
            let Ok(firm) = self.org_registry.live(&key) else { return false };
            if !self.convened(firm) || !self.organization_operating(key.as_str()) { return false; }
            pending.extend(firm.parent().cloned());
            if let Some(seat) = self.org_registry.office(&key) {
                pending.extend(seat.incumbent.iter().chain(&seat.acting).chain(&seat.designated)
                    .filter_map(|p| match p { Principal::Organization(org) => Some(org.clone()), _ => None }));
            }
            if matches!(firm.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange) {
                pending.extend(self.constituency(&key, Power::Capital).into_iter().filter_map(|(p, n)|
                    match p { Principal::Organization(org) if n > 0 => Some(org), _ => None }));
            }
        }
        true
    }

    fn office_eligible(&self, row: &Org, principal: &Principal) -> bool {
        let id = row.id().as_str();
        match principal {
            Principal::Person(p) => {
                if self.population.unit_for_person(p).is_none() { return false; }
                if row.kind() == Kind::Enterprise && !self.person_age_years(p).is_ok_and(|age| age >= 18) {
                    return false;
                }
                if row.kind().is_government() { return self.serves_government(id, p); }
                if let Some(chapter) = self.civic_chapter(id) { return chapter.members.contains(p); }
                if row.kind() == Kind::MilitaryUnit {
                    return self.service.serving_in(id) == Some(p.as_str())
                        && self.service.field_duty(p).is_some_and(|d| d.commanding)
                        || matches!(row.executive(), Some(Leader::Historical{ person, .. }) if person == p);
                }
                if row.charter().succession == Succession::Inheritance && self.org_registry.office(row.id()).is_some_and(|office|
                    office.incumbent.as_ref() == Some(principal)
                        && matches!(&office.predecessor, Some(Principal::Person(previous))
                            if self.registered_child(previous, p))) {
                    return true;
                }
                self.organization(id).is_some_and(|o| self.organization_role(o, p).is_some())
                    || row.kind() == Kind::Department && self.domiciled_elector(row.id(), p)
                    || self.registered_civic_leader(id) == Some(p.as_str())
                    || self.enterprise_equity(id).is_some_and(|e| e.shares.contains_key(p))
            }
            Principal::Faction(slot) => *slot < row.factions().len(),
            Principal::Organization(owner) => self.organization_operating(owner.as_str())
                && match self.chamber(id) {
                    Some(c) => c.members().any(|firm| firm == owner.as_str()),
                    None => row.parent() == Some(owner) && row.can_direct(SuperiorRight::Personnel)
                        || self.corporate_title(row, owner),
                },
        }
    }

    pub(super) fn valid_office_candidate(&self, id: &OrgId, nominee: &Principal) -> bool {
        let Ok(row) = self.org_registry.live(id) else { return false };
        if !self.office_active(row) || !self.office_eligible(row, nominee) { return false; }
        match nominee {
            Principal::Person(p) => row.kind() != Kind::MilitaryUnit
                && !self.in_custody(p)
                && self.person_age_years(p).is_ok_and(|age| age >= 18),
            // A temporary loss of signature suspends exercise of a
            // continuing corporate mandate. It bars a fresh appointment.
            Principal::Organization(owner) if row.kind() == Kind::Enterprise && row.parent().is_none() =>
                self.org_registry.office_control(owner) > 0 && !self.org_registry.office_is_acting(owner),
            Principal::Faction(slot) if row.charter().succession == Succession::Designation =>
                row.factions()[*slot].control.get() > 0 && !row.kind().is_government()
                    && self.civic_chapter(id.as_str()).is_none(),
            _ => !row.kind().is_government() && self.civic_chapter(id.as_str()).is_none(),
        }
    }

    pub fn office_candidates(&self, id: &OrgId) -> Vec<Principal> {
        let Ok(row) = self.org_registry.live(id) else { return Vec::new() };
        if !self.office_active(row) { return Vec::new(); }
        if let Some(chapter) = self.civic_chapter(id.as_str()) {
            return chapter.members.iter().cloned().map(Principal::Person)
                .filter(|p| self.valid_office_candidate(id, p)).collect();
        }
        let mut choices = BTreeSet::new();
        if row.kind() != Kind::MilitaryUnit {
            choices.extend(self.local_delegates(row).into_iter().filter(|candidate|
                !matches!(candidate, Principal::Person(p) if self.in_custody(p))));
            for member in self.organization_members(id.as_str()) {
                let nominee = Principal::Person(member.person.into());
                if self.valid_office_candidate(id, &nominee) { choices.insert(nominee); }
            }
        }
        // A named cabinet or chapter already has a defined roll. Its formal
        // head must come from that roll. A caretaker may still be collective.
        if !row.kind().is_government() {
            choices.extend((0..row.factions().len()).map(Principal::Faction)
                .filter(|p| self.valid_office_candidate(id, p)));
            if let Some(c) = self.chamber(id.as_str()) {
                choices.extend(c.members().filter_map(|firm| OrgId::new(firm).ok())
                    .filter(|key| self.organization_operating(key.as_str())).map(Principal::Organization));
            } else if let Some(parent) = row.parent().filter(|p| row.can_direct(SuperiorRight::Personnel)
                && self.organization_operating(p.as_str())) {
                choices.insert(Principal::Organization(parent.clone()));
            } else if row.kind() == Kind::Enterprise && row.charter().power == Power::Capital {
                for (candidate, _) in self.constituency(id, Power::Capital) {
                    if matches!(&candidate, Principal::Organization(_)) && self.valid_office_candidate(id, &candidate) {
                        choices.insert(candidate);
                    }
                }
            }
        }
        choices.into_iter().collect()
    }

    /// A neutral institutional baseline is used when no personal attributes
    /// are recorded. Political control is already accounted for separately.
    pub fn office_ability(&self, id: &OrgId) -> u8 {
        use super::character_actions::ActionKind;
        let Ok(row) = self.org_registry.live(id) else { return 0 };
        let Some(holder) = self.org_registry.office(id).and_then(Office::effective) else { return 0 };
        let Principal::Person(person) = holder else { return 50 };
        let Some(resources) = self.character_resources(person) else { return 50 };
        let work = match row.kind() {
            Kind::Enterprise | Kind::Bank | Kind::Exchange => ActionKind::Business,
            Kind::MilitaryUnit => ActionKind::Campaign,
            _ => ActionKind::Organize,
        };
        let experience = resources.traits.iter().map(|t| u32::from(t.effect(work).success_bonus_bps)).sum::<u32>();
        (50 + u32::from(resources.reputation) / 400 + (experience / 100).min(25)).min(100) as u8
    }

    pub(super) fn validate_offices(&self) -> io::Result<()> {
        self.validate_regencies()?;
        for (id, office) in &self.org_registry.offices.0 {
            let row = self.org_registry.get(id)?;
            if id.as_str().starts_with("organization:historical_") {
                return Err(invalid("office refers to a compatibility identity"));
            }
            if !self.office_active(row) { continue; }
            if !(0..=self.clock.current_day()).contains(&office.since_day)
                || office.acting.is_some() && office.acting == office.incumbent
                || office.designated.is_some() && office.designated == office.incumbent
                || office.incumbent.iter().chain(office.acting.iter()).chain(office.designated.iter())
                    .any(|p| !self.office_eligible(row, p))
                || office.predecessor.as_ref().is_some_and(|p| match p {
                    Principal::Faction(i) => *i >= row.factions().len(),
                    Principal::Person(p) => !self.identities.contains_key(p),
                    Principal::Organization(p) => p == id || self.org_registry.get(p).is_err(),
                }) {
                return Err(invalid(format!("职务或任职资格无效 {}", id.as_str())));
            }
            if row.kind().is_government() && self.government_cabinet(id.as_str()).is_some_and(|cabinet|
                cabinet.leader.as_deref() != match office.mandate() {
                    Some(Principal::Person(p)) => Some(p.as_str()),
                    _ => None,
                }) {
                return Err(invalid("cabinet and organization head disagree"));
            }
        }
        Ok(())
    }
}
