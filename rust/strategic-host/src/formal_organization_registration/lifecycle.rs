//! A jurisdiction and a cause share one named roster. Historic estimates are never signers.
//! Only the live chapters are staged. The Ledger owns every balance, including subscriptions.
use super::{
    funds::fund_account,
    local_id,
    parties::{Mandate, Platform},
    CivicLegality, GovernmentAnchor, InitialWorld, Organization, OrganizationKind, OrganizationRole,
    MAX_COLLECTIVE_PAYEES,
};
use crate::{
    formal_ledger::{PaymentLeg, MAX_AMOUNT},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[path = "bridge.rs"]
mod bridge;
#[path = "worker_roll.rs"]
mod worker_roll;
#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Charter {
    pub quorum: usize,
    pub entry_fee: i64,
    pub daily_capacity: usize,
    pub split_bp: u16,
    pub reunion_bp: u16,
    pub persistence: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CivicRegistration {
    pub anchor: GovernmentAnchor,
    pub place: String,
    pub name: String,
    pub kind: OrganizationKind,
    pub legality: CivicLegality,
    pub charter: Charter,
    pub platform: Platform,
}

/// Quotes and signed applications for the next employment close. Dissent is
/// measured across the two rolls, including the members of a breakaway.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CivicClose {
    pub wage: i64,
    pub basket: i64,
    pub office_fee: i64,
    pub provider: String,
    pub applicants: BTreeSet<String>,
    pub dissenters: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum CivicState {
    Active,
    Dormant,
    Bankrupt,
    Dissolved,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Chapter {
    pub state: CivicState,
    pub founded: i64,
    pub serial: u64,
    pub coordinator: String,
    pub members: BTreeSet<String>,
    pub platform: Platform,
    pub(super) mandate: Option<Mandate>,
}

impl Chapter {
    pub(super) fn role(&self, actor: &str) -> Option<OrganizationRole> {
        self.members.contains(actor).then_some(if self.coordinator == actor {
            OrganizationRole::Coordinator
        } else {
            OrganizationRole::Member
        })
    }

    // The membership register needs a contact for every nonempty chapter.
    // A change of contact confers no title, signing right or new term.
    fn refresh_contact(&mut self) {
        if !self.members.contains(&self.coordinator) {
            self.coordinator = self.members.first().cloned().unwrap_or_default();
        }
    }

    pub fn represented(&self) -> bool {
        self.state == CivicState::Active && self.mandate.is_some()
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Network {
    pub(super) registration: CivicRegistration,
    serial: u64,
    pub(super) live: BTreeMap<String, Chapter>,
    last_day: i64,
    dissent_days: u32,
    pending: Option<CivicClose>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Retirement {
    pub day: i64,
    pub successor: Option<String>,
    pub returned: i64,
    // The closing roll fixes both the recipients and the centime tie break.
    recipients: BTreeSet<String>,
    batch: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CivicRegistry {
    pub(super) networks: BTreeMap<String, Network>,
    retired: BTreeMap<String, Retirement>,
}

impl CivicRegistry {
    pub(super) fn retain_civic_claims(&self, ledger: &crate::formal_ledger::Ledger, live: &mut crate::formal_ledger::Retention) {
        for (key, network) in &self.networks {
            let daily = format!("civic_day:{key}:");
            let opening = format!("civic_open:{key}:");
            for chapter in network.live.values() {
                for person in &chapter.members {
                    if let Some(r) = ledger.personal_receipts(person).find(|r| !r.incoming
                        && r.reference == "civic_entry" && (r.id.starts_with(&daily) || r.id.starts_with(&opening))) {
                        live.ids.insert(r.id.to_owned());
                    }
                }
                if chapter.serial == 1 { live.ids.insert(format!("civic_open:{key}")); }
                live.ids.insert(format!("civic_day:{key}:{}", chapter.founded));
            }
        }
        live.ids.extend(self.retired.values().map(|r| r.batch.clone()));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.networks.is_empty() && self.retired.is_empty()
    }
}

fn chapter_id(network: &str, serial: u64) -> String {
    if serial == 1 {
        format!("organization:{network}")
    } else {
        format!("organization:chapter_{serial}_{network}")
    }
}

pub(super) fn network_key(id: &str) -> Option<&str> {
    let key = id.strip_prefix("organization:")?;
    let key = if let Some(rest) = key.strip_prefix("chapter_") { rest.split_once('_')?.1 } else { key };
    (key.starts_with("movement_") || key.starts_with("civic_")).then_some(key)
}

impl Network {
    fn allocate(&mut self, key: &str, day: i64, members: BTreeSet<String>, platform: Platform) -> io::Result<String> {
        self.serial = self.serial.checked_add(1).ok_or_else(|| invalid("civic serial exhausted"))?;
        let id = chapter_id(key, self.serial);
        let coordinator = members.first().ok_or_else(|| invalid("empty chapter"))?.clone();
        self.live.insert(
            id.clone(),
            Chapter {
                state: CivicState::Active,
                founded: day,
                serial: self.serial,
                coordinator,
                members,
                platform,
                mandate: None,
            },
        );
        Ok(id)
    }

    fn size(&self) -> usize {
        self.live.values().map(|c| c.members.len()).sum()
    }
}

struct Posting {
    id: String,
    from: String,
    to: String,
    amount: i64,
    kind: &'static str,
    purpose: &'static str,
}

#[derive(Default)]
struct Settlement {
    batch: String,
    postings: Vec<Posting>,
    opened: Option<String>,
    retired: BTreeMap<String, Retirement>,
}

impl Settlement {
    fn pay(&mut self, key: &str, from: String, to: String, amount: i64, purpose: &'static str) {
        if amount == 0 {
            return;
        }
        let kind = match purpose {
            "civic_refund" => "crisis_relief",
            "civic_split" | "civic_merger" => "asset_trade",
            _ => "service_fee",
        };
        self.postings.push(Posting { id: format!("{}:{key}", self.batch), from, to, amount, kind, purpose });
    }

    fn retire(
        &mut self,
        world: &InitialWorld,
        id: &str,
        recipients: BTreeSet<String>,
        successor: Option<String>,
        cash: i64,
    ) -> io::Result<()> {
        if world.organization_fund(id).is_none_or(|b| b.reserved != 0) || world.has_organization_capital(id) {
            return Err(invalid("settle outstanding civic claims before liquidation"));
        }
        let retirement = Retirement {
            day: world.clock.current_day(),
            successor,
            recipients,
            returned: cash,
            batch: self.batch.clone(),
        };
        for (person, amount) in retirement.shares() {
            let to = world.personal_fund(person)?;
            self.pay(&format!("refund:{id}:{person}"), fund_account(id), to, amount, "civic_refund");
        }
        if let Some(other) = &retirement.successor {
            self.pay(&format!("merge:{id}"), fund_account(id), fund_account(other), cash, "civic_merger");
        }
        self.retired.insert(id.into(), retirement);
        Ok(())
    }

    fn commit(self, world: &mut InitialWorld, key: &str, net: Network) -> io::Result<()> {
        let identity =
            self.opened.as_ref().map(|id| world.chapter_identity(id, &net.registration)).transpose()?.flatten();
        let minute = world.clock.snapshot().total_minutes;
        let legs: Vec<_> = self
            .postings
            .iter()
            .map(|p| PaymentLeg {
                id: &p.id,
                from: &p.from,
                to: &p.to,
                amount: p.amount,
                kind: p.kind,
                reference: p.purpose,
            })
            .collect();
        if let Some(id) = self.opened.as_deref().filter(|id| world.organization_fund(id).is_none()) {
            world.ledger.open_org_fund_with_payment(&crate::formal_bootstrap::market_party::OrgId::new(id)?, &self.batch, &legs, minute)?;
        } else if !legs.is_empty() || !self.retired.is_empty() || self.opened.is_some() {
            world.ledger.batch_payment(&self.batch, &legs, minute, &BTreeMap::new())?;
        }
        if let Some(org) = identity {
            world.register_civil_org(&org)?;
            world.runtime_organizations.insert(org.id.clone(), org);
        }
        for id in self.retired.keys() {
            world.runtime_organizations.remove(id);
            if let Ok(key) = crate::formal_bootstrap::market_party::OrgId::new(id) {
                world.org_registry.offices.0.remove(&key);
            }
        }
        let chapters: Vec<_> = net.live.keys().cloned().collect();
        // Incorporation by the entire confirmed roll may replace an opening
        // collective placeholder. It cannot displace a vote, deputy or vacancy.
        let founder = self.opened.as_ref().and_then(|id| {
            let seat = crate::formal_bootstrap::market_party::OrgId::new(id).ok()?;
            let office = world.org_registry.office(&seat)?;
            (world.civic_chapter(id).is_none() && !world.org_registry.office_override(&seat)
                && !world.appointment_pending(&seat)
                && matches!(office.incumbent, Some(crate::org_core::Principal::Faction(_))))
                .then(|| (id.clone(), net.live[id].coordinator.clone()))
        });
        // Preserve the outgoing mandate on a legacy roll before replacing it.
        for id in &chapters {
            if world.civic_chapter(id).is_some() {
                world.initialize_organization_office(id);
            }
        }
        let registry = &mut world.organization_members.civic_registry;
        registry.retired.extend(self.retired);
        registry.networks.insert(key.into(), net);
        if let Some((id, officer)) = founder {
            world.record_existing_officer(&id, &officer);
        }
        for id in chapters {
            // Founding imports the original signers once. Subsequent exits,
            // splits and reunions only release people no longer on the roll.
            world.initialize_organization_office(&id);
            world.release_departed_officers(&id);
            if let Ok(key) = crate::formal_bootstrap::market_party::OrgId::new(&id) {
                if let Some(office) = world.org_registry.offices.0.get_mut(&key) {
                    // Roles now follow the office, even while the contact is
                    // merely keeping the register for a collective mandate.
                    office.overridden = true;
                }
            }
        }
        Ok(())
    }
}

impl Retirement {
    fn shares(&self) -> impl Iterator<Item = (&str, i64)> {
        let count = self.recipients.len() as i64;
        self.recipients
            .iter()
            .enumerate()
            .map(move |(i, p)| (p.as_str(), self.returned / count + i64::from((i as i64) < self.returned % count)))
    }
}

impl InitialWorld {
    fn personal_fund(&self, actor: &str) -> io::Result<String> {
        self.ledger.default_account(actor).map(|b| b.account_id.into()).ok_or_else(|| invalid("missing member cash"))
    }

    fn civic_signer(&self, actor: &str, registration: &CivicRegistration) -> bool {
        self.current_place(actor).is_some_and(|place| {
            place == registration.place
                || self
                    .character_location_at(place)
                    .polity_id
                    .and_then(|id| self.government_scaffold_for_polity(id))
                    .is_some_and(|g| g.anchor == registration.anchor)
        }) && self.identities.contains_key(actor)
            && self.person_age_years(actor).is_ok_and(|age| age >= 18)
            && self.ledger.default_account(actor).is_some_and(|b| b.available >= registration.charter.entry_fee)
    }

    /// Signatures authorize one entry debit each. No initial signers leaves a
    /// dormant cause, which can form later on a funded local shortage.
    pub fn register_civic_network(
        &mut self,
        key: &str,
        registration: CivicRegistration,
        signers: BTreeSet<String>,
    ) -> io::Result<String> {
        if !local_id(key) || key.len() > 96 {
            return Err(invalid("invalid civic key"));
        }
        let network = format!("movement_{}_{key}", registration.anchor.0);
        self.open_network(&network, registration, signers, None)?;
        Ok(network)
    }

    /// Enrol an opening organization only by its confirmed, consenting roll.
    /// Estimates, overlapping federations and covert records confer no debit right.
    pub fn enroll_opening_civic(
        &mut self,
        id: &str,
        charter: Charter,
        platform: Platform,
        signers: BTreeSet<String>,
    ) -> io::Result<String> {
        let civic = self.civic_organization(id).ok_or_else(|| invalid("missing opening civic identity"))?;
        let org = self.organization(id).ok_or_else(|| invalid("retired civic identity"))?;
        let key = network_key(id).ok_or_else(|| invalid("invalid civic identity"))?;
        let anchor =
            self.government_scaffold_for_polity(&civic.polity).ok_or_else(|| invalid("unknown polity"))?.anchor;
        let registration = CivicRegistration {
            anchor,
            place: org.place.clone(),
            name: org.name.clone(),
            kind: org.kind,
            legality: civic.legality,
            charter,
            platform,
        };
        let confirmed: BTreeSet<_> = self.organization_members(id).iter().map(|m| m.person.to_owned()).collect();
        if signers.is_empty()
            || signers != confirmed
            || self.has_organization_capital(id)
            || self.character_actions.covert_members.get(id).is_some_and(|m| !m.is_empty())
        {
            return Err(invalid("opening roll or outstanding claims differ"));
        }
        self.open_network(key, registration, signers, self.civic_leader(id).map(str::to_owned))?;
        self.organization_members.volunteers.remove(id);
        Ok(key.into())
    }

    fn open_network(
        &mut self,
        key: &str,
        registration: CivicRegistration,
        signers: BTreeSet<String>,
        leader: Option<String>,
    ) -> io::Result<()> {
        self.validate_registration(key, &registration)?;
        if self.organization_members.civic_registry.networks.contains_key(key)
            || signers.len() > MAX_ROLL
            || signers.iter().any(|person| !self.civic_signer(person, &registration))
        {
            return Err(invalid("duplicate network or unverified civic signatures"));
        }
        let day = self.clock.current_day();
        let mut net =
            Network { registration, live: BTreeMap::new(), serial: 0, last_day: day, dissent_days: 0, pending: None };
        let mut plan = Settlement { batch: format!("civic_open:{key}"), ..Default::default() };
        if !signers.is_empty() {
            let id = self.found_chapter(key, &mut net, signers, &mut plan)?;
            if let Some(person) = leader {
                net.live.get_mut(&id).unwrap().coordinator = person;
            }
        }
        plan.commit(self, key, net)
    }

    fn found_chapter(
        &self,
        key: &str,
        net: &mut Network,
        signers: BTreeSet<String>,
        plan: &mut Settlement,
    ) -> io::Result<String> {
        if !net.live.is_empty() || signers.len() < net.registration.charter.quorum {
            return Err(invalid("civic founding lacks a quorum"));
        }
        let id = net.allocate(key, self.clock.current_day(), signers, net.registration.platform)?;
        for p in &net.live[&id].members {
            plan.pay(p, self.personal_fund(p)?, fund_account(&id), net.registration.charter.entry_fee, "civic_entry");
        }
        plan.opened = Some(id.clone());
        Ok(id)
    }

    pub fn leave_civic_chapter(&mut self, id: &str, actor: &str) -> io::Result<()> {
        let key = network_key(id).ok_or_else(|| invalid("unknown civic chapter"))?;
        let mut net = self.civic_network(key)?.clone();
        let chapter = net.live.get_mut(id).ok_or_else(|| invalid("retired chapter"))?;
        if self.population.unit_for_person(actor).is_none() || !chapter.members.remove(actor) {
            return Err(invalid("not a current member"));
        }
        let mut plan = Settlement { batch: format!("civic_exit:{id}"), ..Default::default() };
        if chapter.members.is_empty() {
            let fund = self.organization_fund(id).ok_or_else(|| invalid("missing closing fund"))?;
            plan.retire(self, id, BTreeSet::from([actor.into()]), None, fund.cash)?;
            net.live.remove(id);
        } else {
            chapter.refresh_contact();
            if chapter.members.len() < net.registration.charter.quorum {
                chapter.state = CivicState::Dormant;
            }
        }
        net.dissent_days = 0;
        let size = net.size();
        if let Some(q) = &mut net.pending {
            q.dissenters.remove(actor);
            if q.dissenters.len() * 2 > size {
                // The signed minority no longer describes the voting roll.
                net.pending = None;
            }
        }
        plan.commit(self, key, net)?;
        Ok(())
    }
}

// Reserve room in the same native batch for office bills and a split or merger.
const MAX_ROLL: usize = MAX_COLLECTIVE_PAYEES - 3;

impl InitialWorld {
    /// One signed close per network, consumed at the next world day boundary.
    pub fn queue_civic_close(&mut self, key: &str, quote: CivicClose) -> io::Result<()> {
        let net = self.civic_network(key)?;
        self.validate_close(net, &quote)?;
        if net.pending.is_some() || quote.applicants.iter().any(|p| !self.civic_signer(p, &net.registration)) {
            return Err(invalid("repeated close or unfunded applicant"));
        }
        self.organization_members.civic_registry.networks.get_mut(key).unwrap().pending = Some(quote);
        Ok(())
    }

    fn validate_close(&self, net: &Network, q: &CivicClose) -> io::Result<()> {
        self.enterprise_account(&q.provider)?;
        if !(1..=MAX_AMOUNT).contains(&q.basket)
            || !(0..=MAX_AMOUNT).contains(&q.wage)
            || !(0..=MAX_AMOUNT).contains(&q.office_fee)
            || q.applicants.len() > MAX_ROLL
            || q.applicants
                .iter()
                .any(|p| !self.identities.contains_key(p) || net.live.values().any(|c| c.members.contains(p)))
            || q.dissenters.len() * 2 > net.size()
            || q.dissenters.iter().any(|p| !net.live.values().any(|c| c.members.contains(p)))
        {
            return Err(invalid("invalid local quote, admission or minority roll"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_civic_closes(&mut self) -> io::Result<()> {
        let keys: Vec<_> = self
            .organization_members
            .civic_registry
            .networks
            .iter()
            .filter(|(_, net)| net.pending.is_some())
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            let mut net = self.civic_network(&key)?.clone();
            let q = net.pending.take().unwrap();
            let day = self.clock.current_day();
            if day <= net.last_day {
                return Err(invalid("repeated civic settlement"));
            }
            if net.last_day != day - 1 {
                net.dissent_days = 0;
            }
            net.last_day = day;
            let mut plan = Settlement { batch: format!("civic_day:{key}:{day}"), ..Default::default() };
            self.close_network(&key, &mut net, q, &mut plan)?;
            plan.commit(self, &key, net)?;
        }
        self.review_local_workers()
    }

    fn close_network(&self, key: &str, net: &mut Network, q: CivicClose, plan: &mut Settlement) -> io::Result<()> {
        let rules = net.registration.charter;
        let pressure = q.basket > q.wage;
        let day = self.clock.current_day();
        let joining: BTreeSet<_> = q
            .applicants
            .into_iter()
            .filter(|p| self.civic_signer(p, &net.registration))
            .take(if net.live.is_empty() { rules.quorum } else { rules.daily_capacity.min(MAX_ROLL - net.size()) })
            .collect();
        if net.live.is_empty() {
            if pressure && joining.len() == rules.quorum {
                self.found_chapter(key, net, joining, plan)?;
            }
            return Ok(());
        }

        let provider = self.enterprise_account(&q.provider)?;
        let mut free = BTreeMap::new();
        let mut solvent = true;
        // Snapshot the operating roll before admitting or splitting. Refund the
        // final departing cohort, never an estimate or a successor's members.
        let roster: Vec<_> = net.live.keys().cloned().collect();
        for id in roster {
            let chapter = net.live.get_mut(&id).unwrap();
            let balance = self.organization_fund(&id).ok_or_else(|| invalid("missing civic fund"))?;
            let paid = balance.available >= q.office_fee;
            let fee = if paid { q.office_fee } else { 0 };
            plan.pay(&format!("office:{id}"), fund_account(&id), provider.clone(), fee, "civic_office");
            free.insert(id.clone(), balance.available - fee);
            solvent &= paid;
            let decline = !paid || q.wage > q.basket;
            let leaving: BTreeSet<_> = chapter
                .members
                .iter()
                .filter(|p| self.population.unit_for_person(p).is_none())
                .chain(
                    chapter
                        .members
                        .iter()
                        .rev()
                        .filter(|p| self.population.unit_for_person(p).is_some())
                        .take(if decline { rules.daily_capacity } else { 0 }),
                )
                .cloned()
                .collect();
            if leaving.len() == chapter.members.len() {
                if balance.reserved != 0 || self.has_organization_capital(&id) {
                    // A lien prevents final deregistration. Keep the claimants
                    // on record until settlement can exhaust the account.
                    chapter.state = CivicState::Bankrupt;
                    solvent = false;
                    continue;
                }
                plan.retire(self, &id, leaving, None, balance.cash - fee)?;
                net.live.remove(&id);
                continue;
            }
            chapter.members.retain(|p| !leaving.contains(p));
            chapter.refresh_contact();
            chapter.state = if !paid {
                CivicState::Bankrupt
            } else if decline || chapter.members.len() < rules.quorum {
                CivicState::Dormant
            } else {
                CivicState::Active
            };
        }

        let dissenters: BTreeSet<_> =
            q.dissenters.into_iter().filter(|p| net.live.values().any(|c| c.members.contains(p))).collect();
        let dissent = dissenters.len() * 10_000;
        if net.live.len() == 2 && dissent <= net.size() * usize::from(rules.reunion_bp) {
            let retired = net.live.iter().max_by_key(|(_, c)| c.serial).unwrap().0.clone();
            let survivor = net.live.keys().find(|id| **id != retired).unwrap().clone();
            if self.organization_fund(&retired).unwrap().reserved == 0 && !self.has_organization_capital(&retired) {
                let old = net.live.remove(&retired).unwrap();
                let remaining = net.live.get_mut(&survivor).unwrap();
                remaining.members.extend(old.members);
                if solvent && q.wage <= q.basket && remaining.members.len() >= rules.quorum {
                    remaining.state = CivicState::Active;
                }
                plan.retire(self, &retired, BTreeSet::new(), Some(survivor), free[&retired])?;
            }
        }

        if !pressure || !solvent || net.live.is_empty() {
            net.dissent_days = 0;
            return Ok(());
        }
        let id = net.live.iter().min_by_key(|(_, c)| (c.members.len(), c.serial)).unwrap().0.clone();
        let parent = net.live.get_mut(&id).unwrap();
        parent.members.extend(joining.iter().cloned());
        if parent.members.len() >= rules.quorum {
            parent.state = CivicState::Active;
        }

        let count = net.size();
        let moved = dissenters.len();
        let minority = net.live.len() == 1 && moved * 2 <= count && dissent >= count * usize::from(rules.split_bp);
        net.dissent_days = if minority { net.dissent_days.saturating_add(1) } else { 0 };
        let mut redirect = 0;
        if net.dissent_days >= rules.persistence && moved >= rules.quorum && count - moved >= rules.quorum {
            let parent = net.live.get_mut(&id).unwrap();
            parent.members.retain(|p| !dissenters.contains(p));
            parent.refresh_contact();
            let platform = parent.platform;
            let child = net.allocate(key, day, dissenters, platform)?;
            let prior = free[&id];
            let cash = i128::from(prior) + i128::from(rules.entry_fee) * joining.len() as i128;
            let share = (cash * moved as i128 / count as i128) as i64;
            // Incoming subscriptions cannot finance a debit in this batch.
            // Direct just the uncovered fraction of those receipts to the child.
            redirect = share - share.min(prior);
            plan.pay(
                &format!("split:{child}"),
                fund_account(&id),
                fund_account(&child),
                share.min(prior),
                "civic_split",
            );
            plan.opened = Some(child);
            net.dissent_days = 0;
        }
        for p in joining {
            let from = self.personal_fund(&p)?;
            let portion = rules.entry_fee.min(redirect);
            if portion > 0 {
                plan.pay(
                    &format!("child:{p}"),
                    from.clone(),
                    fund_account(plan.opened.as_ref().unwrap()),
                    portion,
                    "civic_entry",
                );
                redirect -= portion;
            }
            plan.pay(&p, from, fund_account(&id), rules.entry_fee - portion, "civic_entry");
        }
        Ok(())
    }
}
