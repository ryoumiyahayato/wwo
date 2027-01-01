use super::*;
use super::super::organization_registration::GovernmentStatus;
use crate::administrative::AdminId;

#[cfg(test)]
mod tests;

impl Power {
    pub fn label(self) -> &'static str {
        match self { Self::Capital => "资本", Self::Members => "支持", Self::Command => "指挥" }
    }
}

impl InitialWorld {
    // Resolve the registered address, including a formal seat or a dated
    // station not present in the static place table. Never use travel.place.
    pub(super) fn home_district(&self, person: &str) -> Option<AdminId> {
        let home = self.person_home(person)?;
        self.character_location_at(home).admin_id.or_else(||
            self.administrative_opening.station_district(self.transport(), home))
    }

    // Keep track of the outgoing roll even if the district is temporarily
    // occupied and the resident can no longer exercise the franchise.
    pub(in crate::formal_bootstrap) fn home_dominion(&self, person: &str) -> Option<&OrgId> {
        let row = self.district_government_scaffold(self.home_district(person)?)?;
        if row.status != GovernmentStatus::Dominion { return None; }
        Some(self.org_registry.reporting_row(&row.organization)?.id())
    }

    /// In self-governing territories the electorate is derived from the
    /// population register. A traveller, a taxpayer elsewhere in the empire
    /// or a resident of an occupied district cannot acquire a local mandate.
    pub fn domiciled_elector(&self, id: &OrgId, person: &str) -> bool {
        let Some((subject, _)) = self.fiscal_subject(id.as_str()) else { return false };
        if subject.status != GovernmentStatus::Dominion || subject.organization != id.as_str() { return false; }
        // A sampled border station cannot override a residence registered
        // to another population account. Opening officeholders may have a
        // dedicated pool in their own polity instead of a census partition.
        let Some(unit) = self.population.unit_for_person(person) else { return false };
        let Some(parent) = self.population.parent_unit(unit) else { return false };
        if self.sources.polity_population_bindings().get(&subject.polity).map(String::as_str) != Some(parent)
            && parent.strip_prefix("opening_avatar:") != Some(subject.polity.as_str()) {
            return false;
        }
        let Some(district) = self.home_district(person) else { return false };
        self.imperial_district(district).is_some_and(|(local, _)| local.anchor == subject.anchor)
            && self.person_age_years(person).is_ok_and(|n| n >= 18)
    }

    /// Only existing delegates are listed on a local ballot. The electorate
    /// stays aggregate until a named character has actually obtained a seat.
    pub(in crate::formal_bootstrap) fn local_delegates(&self, row: &Org) -> Vec<Principal> {
        if row.kind() != Kind::Department || row.charter().succession != Succession::Election {
            return Vec::new();
        }
        let id = row.id();
        let Some(body) = self.org_registry.councils.sessions.get(id) else { return Vec::new() };
        body.participation.iter().filter_map(|(actor, p)| {
            let slot = p.joined?;
            (self.domiciled_elector(id, actor) && self.represents_faction(id, slot, actor))
                .then(|| Principal::Person(actor.clone()))
        }).collect()
    }

    pub fn council_member(&self, id: &OrgId, person: &str) -> bool {
        let raw = id.as_str();
        // A local mandate cannot become its own source of eligibility once
        // the officeholder no longer belongs to this electorate.
        if self.fiscal_subject(raw).is_some_and(|(s, _)| s.status == GovernmentStatus::Dominion) {
            return self.domiciled_elector(id, person);
        }
        self.population.unit_for_person(person).is_some() && (
            self.org_registry.office_held_by(id, person)
            || self.effective_organization_role(raw, person).is_some()
            || self.serves_government(raw, person)
            || self.service.serving_in(raw) == Some(person)
            || self.character_is_member(raw, person)
            || self.private_credit().banks.contains_key(raw)
                && self.bank_capital_votes(raw).is_some_and(|v| v.iter().any(|(p, _)|
                    matches!(p, Principal::Person(s) if s == person)))
        )
    }

    pub fn participation(&self, id: &OrgId, person: &str) -> Participation {
        let Some(body) = self.org_registry.councils.sessions.get(id) else { return Participation::default() };
        let mut p = body.participation.get(person).copied().unwrap_or_default();
        if let Some((slot, until)) = self.active_pledge(id, person) {
            if p.support != Some(slot) { p = Participation::default(); }
            p.support = Some(slot);
            p.pledged_until = until;
        }
        if p != Participation::default() && self.council_member(id, person) { p } else { Participation::default() }
    }

    /// A serving officer is not by definition a faction leader. Old political
    /// seats, where still valid, and elected chairs are the only exceptions.
    pub fn faction_chair(&self, id: &OrgId, slot: usize) -> Option<&str> {
        let row = self.org_registry.live(id).ok()?;
        row.factions().get(slot)?;
        // The army stores the commission in its ruling seat, including
        // when a former player's commission is converted to a named one.
        let legacy = match row.leader(slot) {
            _ if row.kind() == Kind::MilitaryUnit && slot == row.ruling_faction() => None,
            Some(Leader::Historical { person, .. }) => Some(person.as_str()),
            Some(Leader::Player) => Some(self.player.as_str()),
            _ => None,
        };
        legacy.filter(|p| self.council_member(id, p)).or_else(|| {
            self.org_registry.councils.sessions.get(id)?.participation.iter().find_map(|(person, p)| {
                (p.joined == Some(slot) && p.chair_until > self.clock.current_day()
                    && self.council_member(id, person)).then_some(person.as_str())
            })
        })
    }

    pub fn represents_faction(&self, id: &OrgId, slot: usize, person: &str) -> bool {
        if !self.personal_signature_available(person) { return false; }
        if self.faction_chair(id, slot) == Some(person) { return true; }
        let member = self.participation(id, person);
        member.joined == Some(slot) && member.representative_until > self.clock.current_day()
    }

    fn admit_participant(&self, id: &OrgId, slot: Option<usize>) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.personal_signature_available(&self.player) { return Err(invalid("本人当前无法参加派内事务")); }
        let row = self.meeting_body(id)?;
        if !self.council_member(id, &self.player)
            || slot.is_some_and(|s| s >= row.factions().len()) {
            return Err(invalid("须是本组织在籍成员，且派系仍然存在"));
        }
        Ok(())
    }

    pub fn support_faction(&mut self, id: &OrgId, slot: Option<usize>) -> io::Result<()> {
        self.admit_participant(id, slot)?;
        let mut p = self.participation(id, &self.player);
        if p.support == slot { return Err(invalid("立场未变")); }
        if p.pledged_until > self.clock.current_day() {
            return Err(invalid("支持承诺到期后才可改换立场"));
        }
        if p.joined.is_some() && p.joined != slot {
            return Err(invalid("须先退派才能改换立场"));
        }
        p.support = slot;
        let person = self.player.clone();
        self.chamber_mut(id).participation.insert(person.clone(), p);
        Ok(())
    }

    pub fn returnable_faction_mandate(&self, id: &OrgId, slot: usize) -> Option<(i64, Option<u64>)> {
        let p = self.participation(id, &self.player);
        let day = self.clock.current_day();
        if p.joined != Some(slot) || p.representative_until <= day || p.chair_until > day
            || self.faction_chair(id, slot) == Some(self.player.as_str())
            || !self.personal_signature_available(&self.player) { return None; }
        Some((p.representative_until, self.delegate_receipt(id, slot, p.representative_until)))
    }

    pub fn return_faction_mandate(&mut self, id: &OrgId, slot: usize, mandate: (i64, Option<u64>)) -> io::Result<()> {
        self.admit_participant(id, Some(slot))?;
        if self.returnable_faction_mandate(id, slot) != Some(mandate) {
            return Err(invalid("已无对应的独立代表授权，或本人正担任派系领袖"));
        }
        let actor = self.player.clone();
        self.chamber_mut(id).participation.get_mut(&actor)
            .ok_or_else(|| invalid("派籍已失效"))?.representative_until = 0;
        self.clear_delegate_instructions(id, slot);
        Ok(())
    }

    pub fn join_faction(&mut self, id: &OrgId, slot: Option<usize>) -> io::Result<()> {
        self.admit_participant(id, slot)?;
        let mut p = self.participation(id, &self.player);
        if p.joined == slot { return Err(invalid("派籍未变")); }
        if slot.is_some() && (p.joined.is_some() || slot != p.support) {
            return Err(invalid("须先支持该派，并退出其他派系"));
        }
        if slot.is_some() && (0..self.org_registry.live(id)?.factions().len()).any(|i|
            Some(i) != slot && self.faction_chair(id, i) == Some(self.player.as_str())) {
            return Err(invalid("已有其他派系的领导职务"));
        }
        let former = p.joined;
        p.joined = slot;
        p.joined_day = slot.map(|_| self.clock.current_day());
        p.representative_until = 0;
        p.chair_until = 0;
        p.delivered = 0;
        let person = self.player.clone();
        self.chamber_mut(id).participation.insert(person.clone(), p);
        if let Some(previous) = former {
            self.chamber_mut(id).drop_commissions(&person);
            if !self.represents_faction(id, previous, &self.player) {
                self.clear_delegate_instructions(id, previous);
            }
        }
        Ok(())
    }

    pub fn seek_faction_chair(&mut self, id: &OrgId, slot: usize) -> io::Result<()> {
        self.admit_participant(id, Some(slot))?;
        let day = self.clock.current_day();
        let mut p = self.participation(id, &self.player);
        if p.joined != Some(slot) || p.representative_until <= day
            || !p.joined_day.is_some_and(|d| d + 30 <= day) {
            return Err(invalid("须入派满三十日并持有效代表授权"));
        }
        if self.faction_chair(id, slot).is_some() { return Err(invalid("已有在任派系领袖")); }
        let support = self.support_weights(id);
        let total: u64 = support.iter().map(|&n| u64::from(n)).sum();
        if u64::from(support[slot]) * 2 < total || (p.delivered == 0
            && self.organization_control_bps(id.as_str(), &self.player) < 3000) {
            return Err(invalid("须取得至少半数支持，并有履约实绩或三成组织影响力"));
        }
        p.chair_until = day + 365;
        let actor = self.player.clone();
        self.chamber_mut(id).participation.insert(actor, p);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn leave_organization_factions(&mut self, org: &str, person: &str) {
        let Ok(id) = OrgId::new(org) else { return };
        if let Some(chamber) = self.org_registry.councils.sessions.get_mut(&id) {
            chamber.drop_commissions(person);
            chamber.participation.remove(person);
            for m in chamber.motions.iter_mut().filter(|m| m.stage.open()) {
                m.stances.retain(|s| s.author.as_deref() != Some(person));
            }
        }
    }

    // Only bodies with a recorded affiliation can retain a former
    // employee's mandate. Recheck after releasing any job-bound office.
    pub(in crate::formal_bootstrap) fn release_ended_work_mandates(&mut self, person: &str) {
        let lost: Vec<_> = self.org_registry.councils.sessions.iter()
            .filter(|(id, body)| body.participation.contains_key(person)
                && self.org_registry.get(id).is_ok_and(|row| row.kind() == Kind::Enterprise)
                && !self.council_member(id, person))
            .map(|(id, _)| id.clone()).collect();
        for id in lost { self.leave_organization_factions(id.as_str(), person); }
    }

    pub(in crate::formal_bootstrap) fn release_faction_memberships(&mut self, person: &str) {
        for body in self.org_registry.councils.sessions.values_mut() {
            body.participation.remove(person);
            for m in body.motions.iter_mut().filter(|m| m.stage.open()) {
                // Keep an exchanged promise as a receipt. A former voter
                // has no weight on the live register and transfers no pledge.
                m.stances.retain(|s| s.agreement || s.author.as_deref() != Some(person)
                    && !matches!(&s.principal, Principal::Person(p) if p == person));
            }
        }
    }

    /// Social support is independent of the command structure and the share
    /// register. Household sentiment and fulfilled commitments change it.
    pub fn support_weights(&self, id: &OrgId) -> Vec<u32> {
        let Ok(org) = self.org_registry.live(id) else { return Vec::new() };
        let chamber = self.org_registry.councils.sessions.get(id);
        let shift = if matches!(org.kind(), Kind::Guild | Kind::Party) {
            self.local_support_shift(id)
        } else { 0 };
        let mut seats: Vec<u32> = org.factions().iter().enumerate().map(|(i, f)| {
            let standing = chamber.map_or(0, |c| i32::from(c.reputation[i]));
            let alignment = match i { 0 => -shift, 1 => shift, _ => 0 };
            (100 + standing + alignment + i32::from(f.traits.zeal.get()) / 2
                + i32::from(f.traits.gratitude.get()) / 3
                - i32::from(f.traits.greed.get()) / 2
                - i32::from(f.discontent.get())).max(1) as u32
        }).collect();
        if let Some(body) = chamber {
            for person in body.participation.keys().map(String::as_str).chain(self.returning_supporters(body)) {
                if let Some(n) = self.participation(id, person).support.and_then(|slot| seats.get_mut(slot)) {
                    *n = n.saturating_add(1);
                }
            }
        }
        seats
    }

    fn title_principal(&self, title: &str) -> Option<Principal> {
        if title.starts_with("firm:") {
            let id = &self.organizations().find(|r| r.firm.as_deref() == Some(title))?.id;
            let key = OrgId::new(id).ok()?;
            self.org_registry.live(&key).ok()?;
            return Some(Principal::Organization(key));
        }
        if title.starts_with("person:") {
            let owner = self.estate_owner(title);
            if self.population.unit_for_person(owner).is_some() {
                return Some(Principal::Person(owner.to_owned()));
            }
            if owner == title { return None; }
            let key = OrgId::new(owner).ok()?;
            self.org_registry.live(&key).ok()?;
            return Some(Principal::Organization(key));
        }
        let key = OrgId::new(title).ok()?;
        self.org_registry.live(&key).ok()?;
        Some(Principal::Organization(key))
    }

    pub(super) fn bank_capital_votes(&self, raw: &str) -> Option<Vec<(Principal, u64)>> {
        let bank = self.private_credit().banks.get(raw)?;
        if bank.capital_paid <= 0 || bank.equity_returned > 0 { return Some(Vec::new()); }
        let mut registered = BTreeMap::<Principal, i128>::new();
        for flow in self.private_credit().flows.values()
            .filter(|r| r.to == bank.account && r.kind == "bank_capital") {
            let title = self.ledger.payment_party(&flow.id, true).and_then(|p| self.title_principal(p))
                .unwrap_or(Principal::Faction(0));
            *registered.entry(title).or_default() += i128::from(flow.amount);
        }
        // The bank also owes rescuers a liquidation claim. Only subscription
        // receipts convey franchise, including any collective subscription.
        // Use paid minor units. Rounding equal subscriptions to a percentage
        // before the vote could manufacture an election winner.
        Some(registered.into_iter().map(|(p,n)| (p,n as u64)).collect())
    }

    fn capital_franchise(&self, row: &Org) -> Vec<(Principal, u64)> {
        let raw = row.id().as_str();
        if self.removed_factory(raw) { return Vec::new(); }
        if let Some(mixed) = self.mixed_capital(raw) {
            let mut combined = BTreeMap::<Principal, u64>::new();
            for (holder, weight) in mixed {
                let owner = if holder.is_empty() { Principal::Faction(0) }
                    else if let Some(p) = self.title_principal(&holder) { p }
                    else { return Vec::new() };
                *combined.entry(owner).or_default() += weight;
            }
            return combined.into_iter().collect();
        }
        if let Some(eq) = self.enterprise_equity(raw) {
            let mut register = BTreeMap::new();
            for (holder, &share) in &eq.shares {
                if let Some(p) = self.title_principal(holder).filter(|_| share > 0) {
                    *register.entry(p).or_insert(0u64) += u64::from(share);
                }
            }
            return register.into_iter().collect();
        }
        if let Some(votes) = self.bank_capital_votes(raw) { return votes; }
        // The partnership receipt records a paid subscription. An acting
        // manager may use the business account but cannot cast this vote.
        if let Some(payer) = self.ledger.payment_party(&format!("partnership:{raw}"), true) {
            return self.title_principal(payer).into_iter().map(|p| (p,10_000)).collect();
        }
        let title = self.proprietor(row);
        let sole = match row.owner() {
            Owner::Person(p) => Some(p.as_str()),
            Owner::Organization(org) => Some(org.as_str()),
            _ => title.as_deref().or_else(|| {
                let org = self.organization(raw)?;
                let person = org.principal()?;
                self.registered_site_owner(org, person).then_some(person)
            }),
        };
        if let Some(owner) = sole.and_then(|p| self.title_principal(p)) {
            return vec![(owner, 10_000)];
        }
        // An opening joint-stock firm with unnamed subscribers has one
        // collective capital constituency. This conveys neither new money nor
        // transferable shares, nor the executive's personal right to vote it.
        if matches!(row.kind(), Kind::Bank | Kind::Enterprise)
            && !self.public_proprietor(row) && matches!(row.owner(), Owner::Independent) {
            return vec![(Principal::Faction(0), 10_000)];
        }
        Vec::new()
    }

    pub fn constituency(&self, id: &OrgId, basis: Power) -> Vec<(Principal, u64)> {
        let Ok(row) = self.org_registry.live(id) else { return Vec::new() };
        match basis {
            Power::Capital => self.capital_franchise(row),
            Power::Members => self.support_weights(id).into_iter().enumerate()
                .map(|(i, w)| (Principal::Faction(i), u64::from(w))).collect(),
            Power::Command => self.org_registry.office_holder(id).into_iter()
                .filter(|_| self.org_registry.office_control(id) > 0)
                .map(|p| (p, 1)).collect(),
        }
    }

    /// The signatory of an investing firm has access to the relevant
    /// shareholder docket even without a post in the issuer. This confers
    /// neither membership nor the right to inspect the operating account.
    pub fn has_capital_mandate(&self, id: &OrgId) -> bool {
        self.org_registry.live(id).is_ok_and(|row|
            matches!(row.kind(), Kind::Enterprise | Kind::Bank) && self.convened(row))
            && !self.player_voices(id, Power::Capital).is_empty()
    }

    pub fn may_read_ballots(&self, id: &OrgId, basis: Power) -> bool {
        self.council_access(id) >= 75 || basis == Power::Capital && self.has_capital_mandate(id)
    }

    // The shareholder retains its registered weight in the denominator.
    // No former manager or automatic delegate can exercise a suspended title.
    pub(super) fn vote_suspended(&self, principal: &Principal) -> bool {
        match principal {
            Principal::Person(person) => !self.personal_signature_available(person),
            Principal::Organization(org) => self.meeting_body(org).is_err() || self.org_registry.office_control(org) == 0,
            Principal::Faction(_) => false,
        }
    }

    /// Expiry of a capital-elected term uses the ordinary attendance rule.
    /// A shareholder may vote without qualifying to manage this particular
    /// business. The unallocated stock is one collective actor, never the
    /// political chair with the same index.
    pub(in crate::formal_bootstrap) fn capital_election(
        &self, row: &Org, incumbent: Option<&Principal>, register: Vec<(Principal, u64)>,
    ) -> Option<Principal> {
        let eligible = |p: &Principal| self.valid_office_candidate(row.id(), p);
        let mut attendance = Tally::default();
        let mut ballots = Vec::new();
        for (voter, weight) in register {
            if weight == 0 { continue; }
            if self.vote_suspended(&voter) {
                attendance.count(Ballot::Neutral, weight);
                continue;
            }
            let candidate = if eligible(&voter) {
                Some(voter)
            } else {
                // A shareholder unable to serve can back a continuing
                // director or collective management, or abstain.
                incumbent.into_iter().cloned().chain([Principal::Faction(0)])
                    .find(|nominee| eligible(nominee)
                        && self.issue_preference(row, &voter, &Measure::Appoint(nominee.clone())) >= 5)
            };
            if let Some(candidate) = candidate {
                attendance.count(Ballot::Support, weight);
                ballots.push((candidate, weight));
            } else {
                attendance.count(Ballot::Abstain, weight);
            }
        }
        if !attendance.quorum() { return None; }
        crate::org_core::election_winner(ballots, incumbent)
    }

    pub(super) fn authorized_voice(&self, id: &OrgId, basis: Power, principal: &Principal, actor: &str) -> bool {
        if !self.personal_signature_available(actor) { return false; }
        match principal {
            Principal::Person(p) => p == actor,
            // A representative speaks for the membership. Only the elected
            // chair can exercise an office actually held by that bloc. An
            // unnamed pool of subscribers never becomes personal capital.
            Principal::Faction(slot) => match basis {
                Power::Members => self.represents_faction(id, *slot, actor),
                Power::Capital => false,
                Power::Command => self.faction_chair(id, *slot) == Some(actor)
                    && self.org_registry.office_control(id) > 0
                    && self.org_registry.office_holder(id).as_ref() == Some(principal),
            },
            Principal::Organization(org) => self.org_registry.office_held_by(org, actor)
                && !self.vote_suspended(principal),
        }
    }
}
