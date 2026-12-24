//! Read the current constituencies and organizations at the moment of a new appropriation.
use crate::{
    formal_bootstrap::{market_party::OrgId, regime::LocalGovernance, InitialWorld},
    formal_population::ethos::SocialTraitAxis,
    org_core::parliament::{decide, organization_support, Bill, Veto, Votes},
};
use std::{cmp::Ordering, io};

impl InitialWorld {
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
                    Bill::WarDebt(_) => (mobilization - saving) / 3,
                    Bill::Army(_) | Bill::Navy(_) => (mobilization - 5_000) / 2,
                };
                residents.add(u128::from(count) * turnout, 5_800 + (trust - radical) / 2 + inclination + editorial as i32);
            }
        }
        let mut institutions = Votes::default();
        for org in self.organizations() {
            let district = self.administrative_opening.places.get(&org.place).and_then(|d| self.administrative_state.get(*d));
            let local = district.map_or_else(|| country.is_some_and(|u| self.population.pool_in_scope(&org.unit, u)),
                |d| d.controlling_government_org_id.as_deref() == Some(government));
            if !local || org.id == government { continue; }
            let Some(row) = OrgId::new(&*org.id).ok().and_then(|id| self.organization_registry().live(&id).ok()) else { continue; };
            // Registered bodies have a voice; actual operating positions weight their representation.
            let weight = org.terms.as_ref().map_or(1, |t| t.positions.max(1));
            institutions.add(weight as u128, organization_support(row, false));
        }
        let treasury = self.ledger.default_account(government).map_or(0, |a| a.available);
        let ruling = decide(cabinet.charter(), elected, bill, people, treasury, residents, institutions, cabinet);
        self.report_budget_ruling(government, bill.title(), ruling);
        if ruling.outcome == Ordering::Greater { Ok(()) } else { Err(veto()) }
    }
}
