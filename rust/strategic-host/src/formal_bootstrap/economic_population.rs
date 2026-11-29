use super::{GameClock, InitialWorld};
use std::{collections::BTreeMap, io};

impl InitialWorld {
    pub(super) fn district_labor_availability(&self) -> BTreeMap<String, f64> {
        let mut districts = BTreeMap::<String, (usize, usize)>::new();
        for (id, (center, _)) in &self.administrative_market_book.as_ref().unwrap().districts {
            let (total, open) = districts.entry(center.clone()).or_default();
            *total += 1;
            if self
                .administration()
                .get(*id)
                .is_none_or(|state| !state.contested)
            {
                *open += 1;
            }
        }
        districts
            .into_iter()
            .map(|(id, (total, open))| (id, open as f64 / total as f64))
            .collect()
    }

    pub(super) fn local_economic_inputs(
        &mut self,
        managed: &BTreeMap<String, u64>,
    ) -> BTreeMap<String, crate::formal_macro::LocalInputs> {
        use super::tech::Modifier::*;
        use crate::formal_macro::{LocalInputs, Productivity};
        let districts = self.district_labor_availability();
        let mut book = self
            .administrative_market_book
            .take()
            .expect("opening markets");
        book.collect_population(self);
        let inputs = book
            .nodes
            .iter()
            .map(|(id, node)| {
                let shares = self.customs_shares(&node.unit, id.strip_prefix("market:center:"));
                let count = shares.values().sum::<i64>().max(1) as f64;
                let mut tech = Productivity::default();
                for (owner, n) in shares {
                    let Some(owner) = owner else { continue };
                    let weight = n as f64 / count / 10_000.;
                    let bonus = |kind| {
                        self.technology_modifier_basis_points(&owner, kind)
                            .unwrap_or(0) as f64
                            * weight
                    };
                    tech.efficiency += bonus(ProductionEfficiency);
                    tech.industry += bonus(IndustrialCapacity);
                    tech.crops += bonus(CropYield);
                    tech.health += bonus(PopulationHealth);
                    tech.tax += self.tax_rates(&owner).map_or(0., |r| {
                        f64::from(r.domestic_bp) * weight / super::ai::REVIEW_DAYS as f64
                    });
                }
                let total = self.population.totals()[&node.unit];
                let background = self.population.background(&node.unit).unwrap_or(total);
                let free = total.saturating_sub(managed.get(&node.unit).copied().unwrap_or(0))
                    as f64
                    / background.max(1) as f64;
                let pop = &node.population;
                // Production shifts are suspended in districts under active contest.
                let open = districts.get(id).copied().unwrap_or(1.);
                (
                    id.clone(),
                    LocalInputs {
                        resources: crate::formal_macro::resources::ResourceDay::new(&node.resources,
                            pop.annual_civilian_labor_hours, free * open / 365., &pop.district_hours,
                            |district| self.administration().get(district).is_none_or(|s| !s.contested)),
                        classes: pop.classes.map(|n| n as f64 / pop.residents.max(1) as f64),
                        people: pop.background as f64 * free,
                        hours: pop.annual_civilian_labor_hours as f64 * free * open / 365.,
                        basket: pop
                            .household_demand
                            .iter()
                            .map(|(&g, &q)| {
                                (
                                    g,
                                    q * free * pop.background as f64 / pop.residents.max(1) as f64,
                                )
                            })
                            .collect(),
                        technology: tech,
                    },
                )
            })
            .collect();
        self.administrative_market_book = Some(book);
        inputs
    }

    pub(super) fn settle_population_month(
        &mut self,
        boundary: GameClock,
        protected: &BTreeMap<String, u64>,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>,
    ) -> io::Result<()> {
        let minute = boundary.snapshot().total_minutes;
        let book = self.administrative_market_book.as_ref().unwrap();
        for (pool, center) in &book.pool_markets {
            let node = &self.macro_economy.local[center];
            let external = protected.get(&node.unit).copied().unwrap_or(0);
            let unclassified = self
                .population
                .unclassified(pool)
                .unwrap_or(0)
                .saturating_sub(self.migration_reserved_at(pool));
            let mut mothers = unclassified as f64 * 0.23;
            let mut groups: Vec<_> = self
                .population
                .cohorts_in(pool)
                .map(|(id, definition, n)| {
                    let n = n
                        .saturating_sub(self.service.cohort_serving(pool, id))
                        .saturating_sub(self.migration_reserved_cohort(pool, Some(id)));
                    mothers +=
                        self.population.reproductive_share(id, definition, boundary) * n as f64;
                    (Some(id.clone()), n)
                })
                .collect();
            groups.push((None, unclassified));
            let available: u64 = groups.iter().map(|(_, n)| n).sum();
            let exposure = available.saturating_sub(external) as f64;
            // Monthly scenario rates. Persistent undernutrition suppresses births and elevates mortality.
            let health = 1. + inputs[center].technology.health;
            let rates = [
                0.14 * mothers / available.max(1) as f64 * 30. / 365.
                    * node.nutrition
                    * node.satisfaction.sqrt(),
                0.023 * 30. / 365. / health,
                0.035 * ((0.8 - node.nutrition).max(0.) / 0.8).powi(2) / health,
            ];
            let carry = self
                .macro_economy
                .local
                .get_mut(center)
                .unwrap()
                .demographic_remainders
                .entry(pool.clone())
                .or_default();
            let [births, natural, famine] = std::array::from_fn(|i| {
                let expected = exposure * rates[i] + carry[i];
                carry[i] = expected.fract();
                expected.floor() as u64
            });
            let deaths = (natural + famine).min(exposure as u64);
            // Cumulative apportionment preserves the death count and protected cohort assignments.
            let mut covered = 0u64;
            let mut removed = 0u64;
            for (id, n) in groups {
                covered += n;
                let target = (u128::from(deaths) * u128::from(covered)
                    / u128::from(available.max(1))) as u64;
                let loss = target - removed;
                if loss > 0 {
                    match id {
                        Some(id) => self
                            .population
                            .record_cohort_deaths(pool, &id, loss, minute)?,
                        None => self
                            .population
                            .record_anonymous_deaths(pool, loss, minute)?,
                    }
                    removed += loss;
                }
            }
            if births > 0 {
                self.population
                    .record_anonymous_births(pool, births, minute)?;
            }
            self.macro_economy
                .local
                .get_mut(center)
                .unwrap()
                .famine_deaths += deaths.saturating_sub(natural);
        }
        Ok(())
    }
}
