//! One assembly per geographic jurisdiction. Policy axes are import duty,
//! domestic tax, labor protection and public spending, all in basis points.
//! A vote changes the next policy input. It never issues money or pays wages.
use super::{
    funds::fund_account,
    lifecycle::{network_key, CivicRegistration, CivicState},
    CivicLegality, GovernmentAnchor, InitialWorld, OrganizationKind,
};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{PaymentLeg, MAX_AMOUNT},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeMap, io};

#[path = "parties/hearings.rs"]
mod hearings;

#[cfg(test)]
#[path = "parties_tests.rs"]
mod tests;

pub type Policy = [u16; 4];
const BP: u128 = 10_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Class {
    Wage,
    Smallholder,
    Artisan,
    Merchant,
    Owner,
    /// A resident with no current occupation on file. No class is assigned.
    Unclassified,
}

/// The host supplies disjoint resident counts, never sums of organization rolls.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub class: Class,
    pub people: u64,
    pub culture: u8,
    pub faith: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Exposure {
    pub tax_tolerance: u16,
    pub staple_share: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblyRules {
    pub classes: [Exposure; 5],
    pub low: Policy,
    pub high: Policy,
    pub step: Policy,
    /// Campaign, attendance, delegation and bulletin service fees in minor units.
    pub fees: [i64; 4],
    pub campaign_gain: u16,
    pub absence_bp: u16,
    /// Own support, targeted delegation, public bulletin.
    pub influence: [u16; 3],
    pub shock_cap_bp: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Market {
    pub staple_before_duty: u64,
    pub normal_landed: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Platform {
    pub program: Policy,
    pub appeal: [u16; 5],
    pub culture: u8,
    pub faith: u8,
}

impl Platform {
    pub(super) fn valid(&self) -> bool {
        self.program.iter().all(|&p| p <= 10_000)
    }

    fn weight(&self, g: Group, rules: &AssemblyRules, current: Policy, shock: u128, campaign: u16) -> u128 {
        if g.class == Class::Unclassified {
            return [Class::Wage, Class::Smallholder, Class::Artisan, Class::Merchant, Class::Owner]
                .into_iter().map(|class| self.weight(Group { class, ..g }, rules, current, shock, campaign))
                .sum::<u128>() / 5;
        }
        let x = rules.classes[g.class as usize];
        let tax_stress = current[1].saturating_sub(x.tax_tolerance) as u128;
        let tax_cut = current[1].saturating_sub(self.program[1]) as u128;
        let food_stress = shock * x.staple_share as u128 / BP;
        let food_relief =
            current[0].saturating_sub(self.program[0]) as u128 + self.program[3].saturating_sub(current[3]) as u128;
        let fit = (255 - g.culture.abs_diff(self.culture)) as u128 + (255 - g.faith.abs_diff(self.faith)) as u128;
        1 + self.appeal[g.class as usize] as u128
            + fit
            + campaign as u128
            + (tax_stress * tax_cut + food_stress * food_relief) / BP
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PolicyAction {
    Campaign,
    Whip,
    Lobby(String),
    Bulletin,
}

pub struct PolicyOrder<'a> {
    pub organization: &'a str,
    pub coordinator: &'a str,
    pub action: PolicyAction,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mandate {
    officer: String,
    minute: i64,
    history: usize,
}

fn eligible(r: &CivicRegistration) -> bool {
    r.legality == CivicLegality::Legal
        && matches!(r.kind, OrganizationKind::PoliticalParty | OrganizationKind::ParliamentaryFaction)
}

impl Mandate {
    pub(super) fn valid(&self, world: &InitialWorld, r: &CivicRegistration, founded: i64) -> bool {
        eligible(r)
            && self.minute / MINUTES_PER_DAY >= founded
            && (0..=world.clock.snapshot().total_minutes).contains(&self.minute)
            && world
                .government_scaffold(r.anchor)
                .is_some_and(|g| world.held_office_at(&g.organization, &self.officer, self.minute, Some(self.history)))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bloc {
    kind: OrganizationKind,
    legality: CivicLegality,
    platform: Platform,
    mandate: Option<Mandate>,
    action: Option<PolicyAction>,
}

impl Bloc {
    fn fee(&self, rules: &AssemblyRules) -> io::Result<i64> {
        use CivicLegality::{Legal, SemiLegal};
        use OrganizationKind::*;
        use PolicyAction::*;
        let slot = match (self.legality, self.kind, self.action.as_ref()) {
            (_, _, None) => return Ok(0),
            (Legal, PoliticalParty, Some(Campaign)) => 0,
            (Legal, ParliamentaryFaction, Some(Whip)) if self.mandate.is_some() => 1,
            (Legal, LaborUnion | Conglomerate | Syndicate | SecretSociety, Some(Lobby(_))) => 2,
            (SemiLegal | CivicLegality::Underground, _, Some(Bulletin)) | (_, Underground, Some(Bulletin)) => 3,
            _ => return Err(invalid("action outside the organization's authority")),
        };
        Ok(rules.fees[slot])
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyReport {
    pub support: BTreeMap<String, u64>,
    pub population: u64,
    pub represented: u64,
    pub voting: u64,
    pub fees_paid: i64,
    pub policy: Policy,
}

/// Retain the most recent roll and terms for replay after a split, retirement
/// or change of platform. Earlier invoices remain in the native Ledger.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PolicyRecord {
    pub(super) minute: i64,
    provider: Option<String>,
    ballot: Ballot,
    report: PolicyReport,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    estimates:BTreeMap<String,ChapterEstimate>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ballot {
    rules: AssemblyRules,
    opening: Policy,
    market: Market,
    groups: Vec<Group>,
    blocs: BTreeMap<String, Bloc>,
}

fn coalesce(groups: &[Group]) -> io::Result<Vec<Group>> {
    let mut totals = BTreeMap::new();
    for g in groups {
        let n = totals.entry((g.class, g.culture, g.faith)).or_insert(0_u64);
        *n = n.checked_add(g.people).ok_or_else(|| invalid("population overflow"))?;
    }
    Ok(totals.into_iter().map(|((class, culture, faith), people)| Group { class, culture, faith, people }).collect())
}

// Advisory only. The next hearing replaces these aggregates along with
// the old roll. No names, sample ballots or mandates are retained.
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct ChapterEstimate {
    day:i64, axis:usize, old:u16, new:u16, total:u64, sampled:u64, current:u64, proposed:u64,
}
impl ChapterEstimate {
    fn valid(&self,opening:i64,today:i64)->bool {
        self.day>=opening && self.day<=today && self.day-opening<28 && self.axis<4
            && self.old<=10_000 && self.new<=10_000 && self.old.abs_diff(self.new)==250
            && (2..=32).contains(&self.sampled) && self.sampled<self.total
            && self.current<=self.sampled && self.proposed<=self.sampled
    }
}
impl Ballot {
    fn poll(&self, pressure: u128) -> io::Result<(u64, BTreeMap<String, u64>)> {
        let mut support: BTreeMap<_, _> = self.blocs.keys().map(|id| (id.clone(), 0_u64)).collect();
        let mut population = 0_u64;
        for &g in &self.groups {
            population = population.checked_add(g.people).ok_or_else(|| invalid("population overflow"))?;
            let weights: Vec<_> = self
                .blocs
                .iter()
                .map(|(id, b)| {
                    let gain = if b.action == Some(PolicyAction::Campaign) { self.rules.campaign_gain } else { 0 };
                    (id, b.platform.weight(g, &self.rules, self.opening, pressure, gain))
                })
                .collect();
            let total: u128 = weights.iter().map(|(_, w)| w).sum();
            let mut remaining = g.people;
            let mut remainders = Vec::new();
            for (id, weight) in weights {
                let product = g.people as u128 * weight;
                let whole = (product / total) as u64;
                *support.get_mut(id).unwrap() += whole;
                remaining -= whole;
                remainders.push((Reverse(product % total), id));
            }
            remainders.sort_unstable();
            for (_, id) in remainders.into_iter().take(remaining as usize) {
                *support.get_mut(id).unwrap() += 1;
            }
        }
        Ok((population, support))
    }

    fn vote(&self) -> io::Result<PolicyReport> {
        let r = &self.rules;
        if self.blocs.is_empty()
            || self.market.normal_landed == 0
            || r.absence_bp > 10_000
            || r.influence[0] == 0
            || r.fees.iter().any(|v| !(1..=MAX_AMOUNT).contains(v))
            || r.classes.iter().any(|x| x.tax_tolerance > 10_000 || x.staple_share > 10_000)
            || (0..4).any(|k| {
                r.low[k] > self.opening[k] || self.opening[k] > r.high[k] || r.high[k] > 10_000 || r.step[k] == 0
            })
        {
            return Err(invalid("invalid assembly terms or missing base price"));
        }
        let mut fees_paid = 0_i64;
        for bloc in self.blocs.values() {
            if !bloc.platform.valid() {
                return Err(invalid("invalid policy proposal"));
            }
            if let Some(PolicyAction::Lobby(target)) = &bloc.action {
                if self.blocs.get(target).is_none_or(|b| b.mandate.is_none()) {
                    return Err(invalid("no represented lobbying counterpart"));
                }
            }
            fees_paid = fees_paid
                .checked_add(bloc.fee(r)?)
                .filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("policy service fee overflow"))?;
        }
        let landed = self.market.staple_before_duty as u128 * (BP + self.opening[0] as u128);
        let normal = self.market.normal_landed as u128 * BP;
        let pressure = (landed.saturating_sub(normal) * BP / normal).min(r.shock_cap_bp as u128);
        let (population, support) = self.poll(pressure)?;
        let mut represented = 0;
        let mut voting = 0;
        let mut tally = [0_u128; 4];
        for (id, bloc) in self.blocs.iter().filter(|(_, b)| b.mandate.is_some()) {
            let seats = support[id];
            represented += seats;
            let votes =
                if bloc.kind == OrganizationKind::ParliamentaryFaction && bloc.action != Some(PolicyAction::Whip) {
                    seats - (seats as u128 * r.absence_bp as u128 / BP) as u64
                } else {
                    seats
                };
            if votes == 0 {
                continue;
            }
            voting += votes;
            let mut mass = r.influence[0] as u128 * seats as u128;
            let mut stance = bloc.platform.program.map(|p| p as u128 * mass);
            for (sender, other) in &self.blocs {
                let strength = match &other.action {
                    Some(PolicyAction::Lobby(target)) if target == id => r.influence[1],
                    Some(PolicyAction::Bulletin) => r.influence[2],
                    _ => continue,
                };
                let weight = strength as u128 * support[sender] as u128;
                mass += weight;
                for (axis, proposal) in stance.iter_mut().zip(other.platform.program) {
                    *axis += weight * proposal as u128;
                }
            }
            for k in 0..4 {
                tally[k] += votes as u128 * ((stance[k] + mass / 2) / mass);
            }
        }
        let mut policy = self.opening;
        if voting > 0 {
            for k in 0..4 {
                let aim = ((tally[k] + voting as u128 / 2) / voting as u128) as u16;
                let low = r.low[k].max(policy[k].saturating_sub(r.step[k]));
                let high = r.high[k].min(policy[k].saturating_add(r.step[k]));
                policy[k] = aim.clamp(low, high);
            }
        }
        Ok(PolicyReport { support, population, represented, voting, fees_paid, policy })
    }
}

pub(super) fn batch_id(anchor: GovernmentAnchor, day: i64) -> String {
    format!("civic_session:{}:{day}", anchor.0)
}

impl InitialWorld {
    pub fn last_policy_session(&self, anchor: GovernmentAnchor) -> Option<&PolicyReport> {
        Some(&self.organization_members.assemblies.get(&anchor)?.report)
    }

    /// Registration, legal status and parliamentary credentials are separate.
    /// A breakaway must receive its own mandate.
    pub fn set_civic_mandate(&mut self, id: &str, officer: &str, grant: bool) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.sign_civic_mandate(id, officer, grant)
    }

    pub(in crate::formal_bootstrap) fn branch_credentials(&self,id:&str)->Option<(i64,usize)> {
        let m=self.civic_chapter(id)?.mandate.as_ref()?;
        Some((m.minute,m.history))
    }

    fn sign_civic_mandate(&mut self, id: &str, officer: &str, grant: bool) -> io::Result<()> {
        let key = network_key(id).ok_or_else(|| invalid("invalid organization"))?;
        let r = self.civic_registration(key).ok_or_else(|| invalid("invalid network"))?;
        let government = &self.government_scaffold(r.anchor).ok_or_else(|| invalid("unknown jurisdiction"))?.organization;
        if !eligible(r) || !self.government_signatory(government, officer)
            || grant && self.civic_chapter(id).is_none_or(|c| c.state != CivicState::Active || c.members.is_empty()) {
            return Err(invalid("missing authority or ineligible bloc"));
        }
        let mandate = grant.then(|| Mandate {
            officer: officer.into(),
            minute: self.clock.snapshot().total_minutes,
            history: self.office_history_count(government).unwrap(),
        });
        self.withdraw_branch_mail(id);
        self.civic_chapter_mut(id).ok_or_else(|| invalid("unknown bloc"))?.mandate = mandate;
        Ok(())
    }

    pub fn propose_civic_policy(&mut self, id: &str, actor: &str, program: Policy) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.require_coordinator(id, actor)?;
        self.refer_civic_position(id, actor, program)
    }

    pub fn hold_policy_session(
        &mut self,
        anchor: GovernmentAnchor,
        opening: Policy,
        rules: AssemblyRules,
        groups: &[Group],
        market: Market,
        provider: Option<&str>,
        orders: &[PolicyOrder<'_>],
    ) -> io::Result<PolicyReport> {
        let minute = self.clock.snapshot().total_minutes;
        let day = self.clock.current_day();
        if self
            .organization_members
            .assemblies
            .get(&anchor)
            .is_some_and(|last| last.minute / MINUTES_PER_DAY >= day || last.report.policy != opening)
        {
            return Err(invalid("repeated assembly or stale policy"));
        }
        let mut blocs = BTreeMap::new();
        for net in
            self.organization_members.civic_registry.networks.values().filter(|n| n.registration.anchor == anchor)
        {
            for (id, chapter) in &net.live {
                if chapter.state != CivicState::Active || chapter.members.is_empty() {
                    continue;
                }
                blocs.insert(
                    id.clone(),
                    Bloc {
                        kind: net.registration.kind,
                        legality: net.registration.legality,
                        platform: chapter.platform,
                        mandate: chapter.mandate.clone(),
                        action: None,
                    },
                );
            }
        }
        for order in orders {
            self.require_coordinator(order.organization, order.coordinator)?;
            let bloc = blocs.get_mut(order.organization).ok_or_else(|| invalid("inactive or foreign bloc"))?;
            if bloc.action.replace(order.action.clone()).is_some() {
                return Err(invalid("duplicate policy action"));
            }
        }
        let ballot = Ballot { rules, opening, market, groups: coalesce(groups)?, blocs };
        let report = ballot.vote()?;
        let batch = batch_id(anchor, day);
        if report.fees_paid > 0 {
            let to = self.enterprise_account(provider.ok_or_else(|| invalid("missing service provider"))?)?;
            let mut invoices = Vec::new();
            for (id, bloc) in &ballot.blocs {
                if bloc.action.is_some() {
                    invoices.push((format!("{batch}:{id}"), self.fund_id(id)?, bloc.fee(&rules)?));
                }
            }
            let legs: Vec<_> = invoices
                .iter()
                .map(|(id, from, amount)| PaymentLeg {
                    id,
                    from,
                    to: &to,
                    amount: *amount,
                    kind: "service_fee",
                    reference: "civic_action",
                })
                .collect();
            self.ledger.batch_payment(&batch, &legs, minute, &BTreeMap::new())?;
        }
        self.organization_members.assemblies.insert(
            anchor,
            PolicyRecord {
                minute,
                provider: provider.filter(|_| report.fees_paid > 0).map(str::to_owned),
                ballot,
                report: report.clone(),
                estimates:BTreeMap::new(),
            },
        );
        Ok(report)
    }

    pub(super) fn validate_policy_sessions(&self) -> io::Result<()> {
        for (&anchor, record) in &self.organization_members.assemblies {
            let ballot = &record.ballot;
            let day = record.minute / MINUTES_PER_DAY;
            let batch = batch_id(anchor, day);
            if record.estimates.iter().any(|(id,e)|!ballot.blocs.contains_key(id) ||
                !e.valid(day,self.clock.current_day()))
                || !(0..=self.clock.snapshot().total_minutes).contains(&record.minute)
                || !ballot.groups.windows(2).all(|w| {
                    let key = |g: &Group| (g.class, g.culture, g.faith);
                    key(&w[0]) < key(&w[1])
                })
                || ballot.vote()? != record.report
                || record.provider.is_some() != (record.report.fees_paid > 0)
                || self.ledger.has_payment_batch(&batch) != record.provider.is_some()
            {
                return Err(invalid("saved policy session cannot be replayed"));
            }
            let provider = record.provider.as_deref().map(|id| self.enterprise_account(id)).transpose()?;
            for (id, b) in &ballot.blocs {
                let r = network_key(id)
                    .and_then(|k| self.civic_registration(k))
                    .ok_or_else(|| invalid("unknown saved bloc"))?;
                let founded = match (self.civic_chapter(id), self.civic_retirement(id)) {
                    (Some(c), _) if c.founded <= day => c.founded,
                    (_, Some(retired)) if retired.day >= day => 0,
                    _ => return Err(invalid("bloc outside its lifetime")),
                };
                if r.anchor != anchor
                    || r.kind != b.kind
                    || r.legality != b.legality
                    || b.mandate.as_ref().is_some_and(|m| m.minute > record.minute || !m.valid(self, r, founded))
                {
                    return Err(invalid("invalid representation in saved assembly"));
                }
                let tx = format!("{batch}:{id}");
                let fee = b.fee(&ballot.rules)?;
                if fee > 0
                    && (!self.ledger.has_payment(
                        &tx,
                        &fund_account(id),
                        provider.as_ref().unwrap(),
                        fee,
                        "service_fee",
                        "civic_action",
                    ) || self.ledger.payment_minute(&tx) != Some(record.minute))
                    || fee == 0 && self.ledger.payment(&tx).is_some()
                {
                    return Err(invalid("policy invoice differs from Ledger"));
                }
            }
        }
        Ok(())
    }
}
