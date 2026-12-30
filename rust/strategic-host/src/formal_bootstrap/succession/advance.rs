use super::*;

// Elected government terms match the constitutional clock. One-year rotation
// and a one-day interim between incumbents are simulation rules.
const ELECTED_DAYS: i64 = 1461;
const ROTATION_DAYS: i64 = 365;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn regular_office_deadline(&self, row: &Org, office: &Office) -> Option<i64> {
        if row.kind().is_government() { return None; }
        let days = match self.succession_law(row) {
            Succession::Election => ELECTED_DAYS,
            Succession::Rotation => ROTATION_DAYS,
            _ => return None,
        };
        Some(office.since_day.saturating_add(days))
    }

    // A fresh appointment vote cannot consume the regular election date.
    // Only a decision already in force may defer the handover.
    pub(in crate::formal_bootstrap) fn appointment_before_election(&self, row: &Org, day: i64) -> bool {
        row.kind().is_government() || self.succession_law(row) != Succession::Election
            || self.org_registry.office(row.id()).is_none_or(|o| o.incumbent.is_none()
                || day.saturating_sub(o.since_day) < ELECTED_DAYS)
    }

    fn succession_law(&self, row: &Org) -> Succession {
        self.regime_government(row.id().as_str()).map_or(row.charter().succession, |g|
            crate::org_core::government_charter(g.clauses(), row.charter().openness).succession)
    }

    // A bloc may vote for a chapter member without a chair of its own.
    // Preference selects a nominee only. The franchise still sets every vote.
    fn chapter_nominee(&self, id: &OrgId, slot: usize, office: &Office, renewal: bool) -> Option<Principal> {
        let chair = self.faction_chair(id, slot);
        let day = self.clock.current_day();
        let members = &self.civic_chapter(id.as_str())?.members;
        members.iter().filter_map(|person| {
            let candidate = Principal::Person(person.clone());
            if (!renewal && (office.incumbent.as_ref() == Some(&candidate)
                || office.predecessor.as_ref() == Some(&candidate)))
                || !self.valid_office_candidate(id, &candidate) { return None; }
            let p = self.participation(id, person);
            let joined = p.joined == Some(slot);
            let rank = (chair == Some(person.as_str()), joined && p.representative_until > day,
                joined, p.joined.is_none(), if joined { p.delivered } else { 0 },
                office.incumbent.as_ref() == Some(&candidate), self.person_age_years(person).ok());
            Some((rank, candidate))
        }).max_by_key(|(rank, _)| *rank).map(|(_, candidate)| candidate)
    }

    pub(in crate::formal_bootstrap) fn automatic_designation(&self, row: &Org, office: &Office) -> Option<Principal> {
        let id = row.id();
        if self.civic_chapter(id.as_str()).is_some() {
            let slot = (0..row.factions().len()).find(|&slot|
                matches!(&office.incumbent, Some(Principal::Person(p))
                    if self.faction_chair(id, slot) == Some(p.as_str())))
                .unwrap_or_else(|| row.ruling_faction());
            return self.chapter_nominee(id, slot, office, false);
        }
        row.factions().iter().enumerate().filter_map(|(slot, bloc)| {
            let nominee = Principal::Faction(slot);
            (office.incumbent.as_ref().or(office.predecessor.as_ref()) != Some(&nominee)
                && self.valid_office_candidate(id, &nominee))
                .then_some((bloc.control.get(), nominee))
        }).max_by_key(|(control, _)| *control).map(|(_, nominee)| nominee)
    }

    fn choose_successor(&self, row: &Org, office: &Office) -> Option<Principal> {
        let id = row.id();
        let prior = office.incumbent.as_ref().or(office.predecessor.as_ref());
        let law = self.succession_law(row);
        let democratic = law == Succession::Election;
        // Cabinets have their own electorate, eligibility and ratification
        // procedure. A generic faction vote cannot interrupt that procedure.
        if row.kind().is_government() && law != Succession::Inheritance { return None; }
        match law {
            Succession::Inheritance => {
                // Existing filiation only. A private will, treasury fallback
                // or a player's political deputy cannot establish descent.
                let Principal::Person(previous) = prior? else { return None };
                let child = if row.kind().is_government() {
                    if let Some(holder) = self.resume_royal_signature(row, office, previous) {
                        return Some(holder);
                    }
                    // The last signer may have outlived the monarch.
                    self.vacant_crown_heir(id.as_str())?
                } else {
                    self.first_child(previous, |p| self.population.unit_for_person(p).is_some())?
                };
                if !self.person_age_years(child).is_ok_and(|age| age >= 18) { return None; }
                if self.civic_chapter(id.as_str()).is_some_and(|chapter| !chapter.members.contains(child)) {
                    return None;
                }
                if row.kind().is_government() {
                    if self.regime_office_for(child).is_some_and(|g| g != id.as_str()) { return None; }
                }
                Some(Principal::Person(child.to_owned()))
            }
            Succession::Designation => office.designated.clone().filter(|p| self.valid_office_candidate(id, p)),
            Succession::Rotation => {
                if self.civic_chapter(id.as_str()).is_some() {
                    let candidates = self.office_candidates(id);
                    let position = prior.and_then(|p| candidates.iter().position(|c| c == p));
                    return position.and_then(|n| candidates.get(n + 1)).or(candidates.first())
                        .filter(|p| office.incumbent.is_some() || prior != Some(*p)).cloned();
                }
                let previous = match prior {
                    Some(Principal::Faction(slot)) => *slot,
                    Some(Principal::Person(p)) => (0..row.factions().len())
                        .find(|&slot| self.faction_chair(id, slot) == Some(p.as_str()))
                        .unwrap_or_else(|| row.ruling_faction()),
                    _ => row.ruling_faction(),
                };
                let slot = (1..=row.factions().len())
                    .map(|n| (previous + n) % row.factions().len())
                    .find(|&n| row.factions()[n].control.get() > 0)?;
                Some(Principal::Faction(slot))
            }
            Succession::Appointment if !row.kind().is_government() && row.charter().power == Power::Command => {
                if self.civic_chapter(id.as_str()).is_some() {
                    // A chapter cannot seat its parent as an individual
                    // member or exercise an appointment reserved to it.
                    if row.can_direct(SuperiorRight::Personnel) || self.org_registry.office_control(id) == 0 {
                        return None;
                    }
                    let Principal::Faction(slot) = office.effective()? else { return None };
                    return self.chapter_nominee(id, *slot, office, false);
                }
                if let Some(parent) = row.parent().filter(|p| self.chamber(id.as_str()).is_none()
                    && row.can_direct(SuperiorRight::Personnel) && self.organization_operating(p.as_str())) {
                    return Some(Principal::Organization(parent.clone()));
                }
                Some(Principal::Faction(row.ruling_faction()))
            }
            Succession::Election | Succession::Appointment => {
                // Each enfranchised bloc nominates its own chair or acts
                // collectively. Only the applicable franchise contributes.
                if !democratic && row.charter().power == Power::Capital && row.can_direct(SuperiorRight::Personnel) {
                    let parent = row.parent()?;
                    return self.organization_operating(parent.as_str())
                        .then(|| Principal::Organization(parent.clone()));
                }
                let basis = self.measure_basis(id, &super::super::council::Measure::Appoint(
                    Principal::Faction(row.ruling_faction()))).ok()?;
                let votes = self.constituency(id, basis);
                if democratic && basis == Power::Capital {
                    return self.capital_election(row, office.incumbent.as_ref(), votes);
                }
                // An ineligible majority retains title. Its absence never
                // converts a minority holding into a unilateral appointment.
                let threshold = if basis == Power::Capital && !democratic {
                    votes.iter().map(|(_, n)| u128::from(*n)).sum::<u128>() / 2
                } else { 0 };
                let eligible = |p: &Principal| self.valid_office_candidate(id, p);
                let chapter = self.civic_chapter(id.as_str()).is_some();
                let shares = votes.into_iter().filter_map(|(principal, weight)| {
                    if weight == 0 || u128::from(weight) <= threshold { return None; }
                    let nominee = if basis == Power::Capital {
                        // Collective subscribers can appoint themselves,
                        // not a political chair with a matching index.
                        principal
                    } else if let Principal::Faction(slot) = principal {
                        if chapter {
                            let renewal = democratic && office.incumbent.is_some();
                            return Some((self.chapter_nominee(id, slot, office, renewal)?, weight));
                        }
                        self.faction_chair(id, slot)
                            .map(|p| Principal::Person(p.into()))
                            .filter(eligible)
                            .unwrap_or(Principal::Faction(slot))
                    } else { principal };
                    (eligible(&nominee) && (democratic || prior != Some(&nominee)
                        || matches!(&nominee, Principal::Organization(_))))
                        .then_some((nominee, weight))
                });
                election_winner(shares, office.incumbent.as_ref())
            }
        }
    }

    pub(in crate::formal_bootstrap) fn interim_officer(&self, row: &Org) -> Principal {
        // Neither a minister nor the first name on a chapter roll obtains
        // a personal signature just because the organization needs a proxy.
        let ruling = row.ruling_faction();
        if row.charter().succession == Succession::Designation && row.factions()[ruling].control.get() == 0 {
            if let Some((slot, _)) = row.factions().iter().enumerate().max_by_key(|(_, f)| f.control.get()) {
                return Principal::Faction(slot);
            }
        }
        Principal::Faction(ruling)
    }

    pub(super) fn due_office_change(&self, row: &Org, office: &Office) -> Option<Office> {
        let day = self.clock.current_day();
        let id = row.id();
        if row.kind().is_government() && self.caretaker_for_regency(id).is_some() { return None; }
        let law = self.succession_law(row);
        let term_due = self.regular_office_deadline(row, office).is_some_and(|deadline| day >= deadline);
        let lost = |p: &Option<Principal>| p.as_ref().is_some_and(|p| !self.office_eligible(row, p)
            || law == Succession::Designation
                && matches!(p, Principal::Faction(slot) if row.factions()[*slot].control.get() == 0));
        let no_tenure = lost(&office.incumbent);
        let proxy_lost = lost(&office.acting) || row.kind().is_government()
            && office.incumbent.is_some() && matches!(office.acting, Some(Principal::Faction(_)));
        let nominee_lost = office.designated.as_ref().is_some_and(|p|
            law != Succession::Designation || lost(&office.designated)
                || self.civic_chapter(id.as_str()).is_some() && !self.valid_office_candidate(id, p)
                    && !matches!(p, Principal::Person(person) if self.in_custody(person)));
        let pending = row.kind().is_government() && self.regime_government(id.as_str()).is_some_and(|g| g.motion.is_some());
        if pending {
            if office.effective().is_some() { return None; }
            let mut interim = office.clone();
            interim.acting = Some(self.interim_officer(row));
            return Some(interim);
        }

        let delegate = law == Succession::Designation && !row.kind().is_government()
            && row.status() == Status::Active && office.incumbent.is_some() && !no_tenure
            && !office.is_acting() && (office.designated.is_none() || nominee_lost)
            && self.org_registry.office_control(id) > 0 && !self.appointment_pending(id)
            && !matches!(&office.incumbent, Some(Principal::Person(p)) if p == &self.player)
            && !matches!(&office.incumbent, Some(Principal::Faction(slot))
                if self.faction_chair(id, *slot) == Some(self.player.as_str()));
        if !term_due && !delegate && !no_tenure && !proxy_lost && !nominee_lost && office.incumbent.is_some() {
            return None;
        }
        let mut next = office.clone();
        if no_tenure { next.vacate(day); }
        if proxy_lost { next.acting = None; }
        if nominee_lost { next.designated = None; }
        if delegate {
            next.designated = self.automatic_designation(row, &next);
        }
        if (term_due || next.incumbent.is_none() && day > next.since_day)
            && row.status() == Status::Active
            && !(if term_due { self.binding_appointment(id) } else { self.appointment_pending(id) }) {
            if let Some(winner) = self.choose_successor(row, &next) {
                next.install(winner, day);
            } else if term_due {
                next.vacate(day);
            }
        }
        if next.incumbent.is_none() && next.acting.is_none() {
            next.acting = Some(self.interim_officer(row));
        }
        (next != *office).then_some(next)
    }

    pub(in crate::formal_bootstrap) fn advance_offices(&mut self) -> io::Result<()> {
        // No all-person scan per organization. Only a contested or vacant
        // seat needs an electorate. Decisions use the same opening-day state.
        self.initialize_offices()?;
        self.advance_regencies()?;
        let changes: Vec<_> = self.org_registry.iter().filter(|row| self.office_active(row))
            .filter_map(|row| {
                let office = self.org_registry.office(row.id())?;
                let next = self.due_office_change(row, office)?;
                Some((row.id().clone(), next))
            }).collect();
        for (id, office) in changes {
            self.commit_office(&id, office)?;
        }
        self.advance_constitutions()
    }
}
