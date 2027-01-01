//! Read the current constituencies and organizations at the moment of a new appropriation.
use crate::{
    formal_bootstrap::{market_party::OrgId, regime::LocalGovernance, InitialWorld,
        organization_registration::{CivicLegality, lifecycle::CivicState}},
    formal_population::ethos::SocialTraitAxis,
    org_core::parliament::{decide, organization_support, Bill, Veto, Votes},
};
use std::{cmp::Ordering, io};

impl InitialWorld {
    fn civic_budget_voice(&self, government: &str, id: &str, bill: Bill) -> Option<(u128, i32)> {
        if self.civic_legality(id) != Some(CivicLegality::Legal) || self.civic_state(id) != Some(CivicState::Active) {
            return None;
        }
        if self.civic_chapter(id).is_some() {
            let (mut programme, voters) = self.hearing_delegation(id, government)?;
            self.branch_program(id,government,&mut programme);
            let rates = self.statutory_rates(government)?;
            let preference = match bill {
                Bill::Rates { domestic_delta, customs_delta } => {
                    let closer = |current: u16, delta: i32, goal: u16| {
                        let distance = i32::from(current) - i32::from(goal);
                        (distance.abs() - (distance + delta).abs()).signum() * 1_500
                    };
                    closer(rates.domestic_bp, domestic_delta, programme[1])
                        + closer(rates.import_bp, customs_delta, programme[0])
                }
                Bill::Labor(_) => (i32::from(programme[2]) - 2500) / 3,
                Bill::Settlement(_) | Bill::Demand(_) => 0,
                Bill::WarDebt(_) | Bill::Army(_) | Bill::Navy(_) => (i32::from(programme[3]) - 2500) / 3,
            };
            return Some((u128::from(voters), preference));
        }
        // Historic constituencies contribute one institutional opinion.
        // Their opening estimates are not mandates or extra residents.
        let [traditional, liberal, national, labour, military] = self.organization_policy_bps(id)
            .unwrap_or([2000; 5]).map(i32::from);
        let position = match bill {
            Bill::Rates { domestic_delta, customs_delta } =>
                (national + traditional - liberal - labour) * customs_delta.signum()
                - (liberal + labour - traditional - military) * domestic_delta.signum(),
            Bill::Labor(_) => labour + liberal - traditional - military,
            Bill::Settlement(_) | Bill::Demand(_) => 0,
                Bill::WarDebt(_) | Bill::Army(_) | Bill::Navy(_) => military + national - liberal - labour,
        };
        let active = self.org_registry.allocation.last_served(id, "activity")
            .is_some_and(|last| self.clock.current_day() - last < 28);
        Some((1, (position / if active { 4 } else { 12 }).clamp(-2000, 2000)))
    }

    pub(in crate::formal_bootstrap) fn review_budget_bill(&mut self, government: &str, bill: Bill) -> io::Result<()> {
        let veto = || io::Error::new(io::ErrorKind::InvalidInput, Veto);
        let cabinet = self.organization_registry().live(&OrgId::new(government)?).map_err(|_| veto())?;
        let elected = self.regime_government(government).is_some_and(|g| g.clauses().local == LocalGovernance::ElectedCouncils);
        let country = self.political_organization(government).and_then(|g| g.opening_polity_id.as_deref())
            .and_then(|p| self.sources.polity_population_bindings().get(p.strip_prefix("state:")?));
        let mut people = 0u64;
        let mut residents = Votes::default();
        let book = self.administrative_market_book();
        for (pool, n) in self.population.resident_pools().filter(|(_, n)| *n > 0) {
            let district = book.and_then(|b| b.fixed_residence_district(pool));
            let local = match district.and_then(|d| self.administrative_state.get(d)) {
                Some(d) => d.controlling_government_org_id.as_deref() == Some(government),
                None => country.is_some_and(|root| self.population.pool_in_scope(pool, root)),
            };
            if !local { continue; }
            people = people.saturating_add(n);
            let profile = self.population.ethos().profile(pool);
            let axis = |a| profile.map_or(5_000, |p| i32::from(p.axis(a).get()));
            let trust = axis(SocialTraitAxis::InstitutionalTrust);
            let radical = axis(SocialTraitAxis::Radicalization);
            let saving = axis(SocialTraitAxis::PrecautionarySaving);
            let mobilization = axis(SocialTraitAxis::CivicMobilization);
            let [nonreaders, readers] = self.population.observed_literacy(pool);
            let turnout = 5_000 + u128::from(readers) * 5_000 / (u128::from(readers) + u128::from(nonreaders)).max(1);
            // Broad census pools vote only with the apportioned population reached by each local press.
            let printed = if self.telegraph.press.is_empty() { Vec::new() } else if let Some(d) = district {
                self.telegraph.press.get(&d).map(|row| vec![(n, row)]).unwrap_or_default()
            } else {
                book.and_then(|b| Some(b.district_resident_portions(pool, b.pool_markets.get(pool)?, n, self.population.named_in_pool(pool))))
                    .into_iter().flatten().filter_map(|(d, count)| {
                        let row = self.telegraph.press.get(&d)?;
                        (self.administrative_state.get(d)?.controlling_government_org_id.as_deref() == Some(government))
                            .then_some((count, row))
                    }).collect()
            };
            for (class, count) in self.population.market_classes(pool, n).into_iter().enumerate() {
                let editorial = printed.iter().map(|(readers, row)| i128::from(*readers) * i128::from(row.ballot(bill, class))).sum::<i128>()
                    / i128::from(n);
                let inclination = match bill {
                    Bill::Rates { domestic_delta, customs_delta } => {
                        // Duties divide wage earners buying provisions and the owners of protected trades.
                        let weight = [2, 1, 2, -1, 1][class];
                        -(domestic_delta / 4 + weight * customs_delta / 4).clamp(-2_000, 3_000)
                    }
                    Bill::Labor(_) => match class { 0 => 900 + radical / 12, 3 => -900, _ => 0 },
                    Bill::Settlement(_) | Bill::Demand(_) => (5_000 - saving) / 3,
                    Bill::WarDebt(_) => (mobilization - saving) / 3,
                    Bill::Army(_) | Bill::Navy(_) => (mobilization - 5_000) / 2,
                };
                residents.add(u128::from(count) * turnout, 5_800 + (trust - radical) / 2 + inclination + editorial as i32);
            }
        }
        let mut institutions = Votes::default();
        for org in self.organizations() {
            let district = self.civic_organization(&org.id).and_then(|c| c.district_id)
                .or_else(|| self.administrative_opening.places.get(&org.place).copied())
                .and_then(|d| self.administrative_state.get(d));
            let local = district.map_or_else(|| country.is_some_and(|u| self.population.pool_in_scope(&org.unit, u)),
                |d| d.controlling_government_org_id.as_deref() == Some(government));
            if !local || org.id == government { continue; }
            let Some(row) = OrgId::new(&*org.id).ok().and_then(|id| self.organization_registry().live(&id).ok()) else { continue; };
            let (weight, leaning) = if org.kind.is_civic() {
                let Some(voice) = self.civic_budget_voice(government, &org.id, bill) else { continue };
                voice
            } else {
                if !self.organization_operating(&org.id) { continue; }
                (org.terms.as_ref().map_or(1, |t| t.positions.max(1)) as u128, 0)
            };
            institutions.add(weight, organization_support(row, false) + leaning);
        }
        let treasury = self.ledger.default_account(government).map_or(0, |a| a.available);
        let ruling = decide(cabinet.charter(), elected, bill, people, treasury, residents, institutions, cabinet, self.budget_delegation(cabinet.id()));
        self.report_budget_ruling(government, bill.title(), ruling);
        if ruling.outcome == Ordering::Greater { Ok(()) } else { Err(veto()) }
    }
}
