//! A hearing samples distinct resident signatories. A poll, a credential
//! and an enacted budget are three separate acts.
use super::*;
use crate::formal_bootstrap::regime::LocalGovernance;
use std::collections::BTreeSet;

const PERIOD: i64 = 28;
const RULES: AssemblyRules = AssemblyRules {
    classes: [
        Exposure { tax_tolerance: 500, staple_share: 7000 },
        Exposure { tax_tolerance: 800, staple_share: 4500 },
        Exposure { tax_tolerance: 900, staple_share: 5000 },
        Exposure { tax_tolerance: 1200, staple_share: 3000 },
        Exposure { tax_tolerance: 1500, staple_share: 2000 },
    ],
    low: [0; 4], high: [10_000; 4], step: [100, 10, 250, 250],
    fees: [20, 10, 15, 5], campaign_gain: 160, absence_bp: 1500, influence: [4, 2, 1],
    shock_cap_bp: 20_000,
};

impl InitialWorld {
    pub fn chapter_hearing_day(&self, anchor: GovernmentAnchor) -> Option<i64> {
        Some(self.organization_members.assemblies.get(&anchor)?.minute / MINUTES_PER_DAY)
    }

    /// A new accreditation cannot retroactively turn an earlier opinion
    /// poll into a delegation. A lapsed roll cannot vote with former members.
    pub(in crate::formal_bootstrap) fn hearing_delegation(&self, id: &str, government: &str) -> Option<(Policy, u64)> {
        let r = self.chapter_registration(id)?;
        let chapter = self.civic_chapter(id)?;
        let record = self.organization_members.assemblies.get(&r.anchor)?;
        let mandate = chapter.mandate.as_ref()?;
        let represented = record.ballot.blocs.get(id)?.mandate.as_ref()?;
        if self.government_scaffold(r.anchor)?.organization != government
            || !eligible(r) || chapter.state != CivicState::Active || mandate.minute != represented.minute
            || mandate.history != represented.history || mandate.officer != represented.officer
            || self.clock.current_day() - record.minute / MINUTES_PER_DAY >= PERIOD { return None; }
        let supporters = record.report.support.get(id).copied()?;
        let attendance = if r.kind == OrganizationKind::ParliamentaryFaction
            && record.ballot.blocs.get(id)?.action != Some(PolicyAction::Whip) {
            supporters - (u128::from(supporters) * u128::from(record.ballot.rules.absence_bp) / BP) as u64
        } else { supporters };
        let votes = attendance.min(chapter.members.iter().filter(|p| self.hearing_resident(p, r.anchor)).count() as u64);
        (votes > 0).then_some((record.report.policy, votes))
    }

    fn hearing_resident(&self, person: &str, anchor: GovernmentAnchor) -> bool {
        if self.population.unit_for_person(person).is_none() || !self.person_age_years(person).is_ok_and(|age| age >= 18) {
            return false;
        }
        self.person_home(person).and_then(|home| {
            let location = self.character_location_at(home);
            location.admin_id.and_then(|d| self.district_government_scaffold(d))
                .or_else(|| self.government_scaffold_for_polity(location.polity_id?))
        }).is_some_and(|g| g.anchor == anchor)
    }

    fn hearing_market(&self, anchor: GovernmentAnchor) -> Option<Market> {
        let g = self.government_scaffold(anchor)?;
        let unit = self.sources.polity_population_bindings().get(&g.polity)?;
        self.macro_economy.markets().get(unit)?.commodities.iter()
            .filter(|(name, stock)| stock.price_centimes > 0 && self.macro_economy.is_staple(name))
            .filter_map(|(name, stock)| {
                let base = self.macro_economy.crisis_base_price(name)?;
                (base > 0).then_some((stock.demanded, Market {
                    staple_before_duty: stock.price_centimes as u64, normal_landed: base as u64,
                }))
            }).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, m)| m)
    }

    pub fn civic_credentials(&self, government: &str) -> Vec<(String, bool)> {
        if !self.government_signatory(government, &self.player) { return vec![]; }
        self.organization_members.civic_registry.networks.values()
            .filter(|n| eligible(&n.registration)
                && self.government_scaffold(n.registration.anchor).is_some_and(|g| g.organization == government))
            .flat_map(|n| n.live.iter())
            .filter(|(_, c)| c.mandate.is_some() || (c.state == CivicState::Active && !c.members.is_empty()))
            .map(|(id, c)| (id.clone(), c.mandate.is_some())).collect()
    }

    pub fn change_civic_credential(&mut self, government: &str, id: &str, grant: bool) -> io::Result<()> {
        if !self.civic_credentials(government).iter().any(|(bloc, current)| bloc == id && *current != grant) {
            return Err(invalid("授权已变更、无权签署或分会不属本辖区"));
        }
        self.set_civic_mandate(id, &self.player.clone(), grant)
    }

    pub(in crate::formal_bootstrap) fn review_chapter_hearings(&mut self, day: i64) -> io::Result<()> {
        if day <= 0 || day % PERIOD != 0 || self.organization_members.civic_registry.networks.is_empty() {
            return Ok(());
        }
        let mut rolls = BTreeMap::<GovernmentAnchor, BTreeSet<&str>>::new();
        let mut credentials = Vec::new();
        for net in self.organization_members.civic_registry.networks.values() {
            let r = &net.registration;
            if self.chapter_hearing_day(r.anchor).is_some_and(|last| last + PERIOD > day) { continue; }
            for (id, c) in &net.live {
                if c.state != CivicState::Active { continue; }
                let mut local = 0;
                for person in &c.members {
                    if !self.hearing_resident(person, r.anchor) { continue; }
                    rolls.entry(r.anchor).or_default().insert(person);
                    local += 1;
                }
                // Elected administrations can recognise a sustained local
                // constituency. Registration alone never issues credentials.
                let minimum = r.charter.quorum.max(3);
                if !eligible(r) || c.mandate.is_some() || c.founded + PERIOD > day || local < minimum
                    || !self.last_policy_session(r.anchor).and_then(|p| p.support.get(id))
                        .is_some_and(|&n| n >= minimum as u64) { continue; }
                let Some(g) = self.government_scaffold(r.anchor) else { continue };
                if !self.regime_government(&g.organization).is_some_and(|g| g.clauses().local == LocalGovernance::ElectedCouncils) {
                    continue;
                }
                if let Some(signer) = self.government_mandate(&g.organization).and_then(|m| m.signatory)
                    .filter(|&person| person != self.player && self.government_signatory(&g.organization, person)) {
                    credentials.push((id.clone(), signer.to_owned()));
                }
            }
        }
        if rolls.is_empty() { return Ok(()); }
        let owners = self.organizations().filter_map(|o| {
            let person = o.principal()?;
            self.registered_site_owner(o, person).then_some(person)
        }).collect::<BTreeSet<_>>();
        let mut hearings = Vec::new();
        for (anchor, people) in rolls {
            let Some(market) = self.hearing_market(anchor) else { continue };
            let Some(gov) = self.government_scaffold(anchor) else { continue };
            let tax = self.statutory_rates(&gov.organization).unwrap_or_default();
            let opening = self.last_policy_session(anchor).map(|s| s.policy)
                .unwrap_or([tax.import_bp, tax.domestic_bp, 2500, 2500]);
            let mut counts = BTreeMap::<Class, u64>::new();
            for person in people {
                let class = if owners.contains(person) { Class::Owner }
                    else if self.work.has_contract(person) { Class::Wage }
                    else { Class::Unclassified };
                *counts.entry(class).or_default() += 1;
            }
            let groups = counts.into_iter().map(|(class, people)| Group {
                class, people, culture: 128, faith: 128,
            }).collect::<Vec<_>>();
            hearings.push((anchor, opening, groups, market));
        }
        for (id, signer) in credentials { self.sign_civic_mandate(&id, &signer, true)?; }
        for (anchor, opening, groups, market) in hearings {
            self.hold_policy_session(anchor, opening, RULES, &groups, market, None, &[])?;
        }
        Ok(())
    }
}
