use super::{GameClock, InitialWorld};
use std::{collections::BTreeMap, io};

impl InitialWorld {
    pub(super) fn local_economic_inputs(
        &mut self,
        managed: &BTreeMap<String, u64>,
    ) -> BTreeMap<String, crate::formal_macro::LocalInputs> {
        use super::tech::Modifier::*;
        use crate::formal_macro::{LocalInputs, Productivity};
        let mut book = self
            .administrative_market_book
            .take()
            .expect("opening markets");
        book.collect_population(self);
        let mut market_open = BTreeMap::<&str, bool>::new();
        for (&district, (center, _)) in &book.districts {
            *market_open.entry(center.as_str()).or_default() |= self.administration()
                .get(district).is_none_or(|state| !state.contested);
        }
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
                    tech.industry += bonus(IndustrialCapacity) + self.crisis_industry_bonus(&owner) * n as f64 / count;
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
                // Contest removes each district's own workers once. Both
                // manufacturing and extraction use the same available hours.
                // If every registered district has shut down, the market also
                // closes unlocated workshops and resource-only fallback slots.
                let share = if market_open.get(id.as_str()).copied().unwrap_or(true) {
                    free / 365.
                } else { 0. };
                let resources = crate::formal_macro::resources::ResourceDay::new(&node.resources,
                    pop.annual_civilian_labor_hours, share, &pop.district_hours,
                    |district| self.administration().get(district).is_none_or(|s| !s.contested));
                let hours = resources.available_labor_hours();
                (
                    id.clone(),
                    LocalInputs {
                        resources,
                        classes: pop.classes.map(|n| n as f64 / pop.residents.max(1) as f64),
                        people: pop.background as f64 * free,
                        hours,
                        reserved_household_cash: self.reserved_migration_cash(id),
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
            // Scenario rates per year. Satisfaction already includes food:
            // material shortages affect fertility without counting all missing
            // meals twice. Acute starvation keeps the former peak mortality.
            const BIRTHS_PER_EXPOSED_WOMAN_YEAR: f64 = 0.16;
            const NATURAL_DEATHS_PER_PERSON_YEAR: f64 = 0.023;
            const ACUTE_FAMINE_DEATHS_PER_PERSON_YEAR: f64 = 0.035 * 365. / 30.;
            const NON_FOOD_FERTILITY_SHARE: f64 = 0.15;
            const MODERATE_NUTRITION_BUFFER: f64 = 0.5;
            const SETTLEMENT_YEARS: f64 = 30. / 365.;
            let health = 1. + inputs[center].technology.health;
            let deprivation = (0.8 - node.nutrition).max(0.) / 0.8;
            let civilian_conditions = 1. - NON_FOOD_FERTILITY_SHARE * (1. - node.satisfaction);
            // A missed fraction of the preferred food basket need not remove
            // the same fraction of conceptions. Keep a smooth response and full
            // suppression at zero nutrition. Acute mortality still uses real meals.
            let fertility_nutrition = node.nutrition * (1. + MODERATE_NUTRITION_BUFFER * (1. - node.nutrition));
            let rates = [
                BIRTHS_PER_EXPOSED_WOMAN_YEAR * mothers / available.max(1) as f64
                    * fertility_nutrition * civilian_conditions,
                NATURAL_DEATHS_PER_PERSON_YEAR / health,
                ACUTE_FAMINE_DEATHS_PER_PERSON_YEAR * deprivation.powi(3) / health
                    * if self.crisis_famine_at(center) { 1.25 } else { 1. },
            ].map(|rate| rate * SETTLEMENT_YEARS);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        administrative::{AdminId, AdminStateTable, AdministrativeOpening, MarketLevel, MarketScope},
        formal_bootstrap::bulk_trade::tests::three_continent_bootstrap,
        formal_macro::resources::Catchment,
    };
    use std::sync::Arc;

    #[test]
    fn contested_district_removes_its_labor_once_from_resource_and_total_hours() {
        let bootstrap = three_continent_bootstrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let center = world.macro_economy.markets()["german_empire"].id.clone();
        let wheat = world.macro_economy.commodity_index("wheat").unwrap();
        let districts = [543, 544].map(|id| AdminId::from_pixel(id).unwrap());
        let named = world.population.totals()["german_empire"]
            - world.population.background("german_empire").unwrap();
        let managed = BTreeMap::from([("german_empire".into(), named)]);
        world.local_economic_inputs(&managed);

        // Each district contributes exactly ten hours per day, independent of
        // its land area. Keep population collection cached while changing contest.
        let resources = Arc::new(Catchment::from(districts.iter()
            .map(|id| Arc::clone(&bootstrap.district_resources.districts[id])).collect::<Vec<_>>()));
        let scope = Arc::new(MarketScope {
            level: MarketLevel::Domestic, center_place: None, domestic_market_id: center.clone(),
        });
        let book = world.administrative_market_book.as_mut().unwrap();
        book.districts.retain(|_, (market, _)| market != &center);
        for id in districts { book.districts.insert(id, (center.clone(), Arc::clone(&scope))); }
        let node = book.nodes.get_mut(&center).unwrap();
        node.resources = resources;
        node.population.annual_civilian_labor_hours = 7_300;
        node.population.district_hours = BTreeMap::from([(districts[0], 3_650), (districts[1], 3_650)]);
        let admin = AdministrativeOpening::decode(&serde_json::to_vec(&serde_json::json!({
            "admin": districts.map(|id| serde_json::json!({
                "id": format!("fixture:district:{}", id.index()), "admin_id": id, "level": 2,
                "registration": {"polity_id": "state:german_empire"}
            })),
            "admin_state": districts.map(|id| serde_json::json!({
                "region_id": format!("fixture:district:{}", id.index()), "admin_id": id,
                "state": {"legal_polity_id": "state:german_empire"}
            }))
        })).unwrap()).unwrap();
        world.administrative_state = admin.initial;
        let open = world.local_economic_inputs(&managed);
        assert_eq!(open[&center].hours, 20.);
        assert_eq!(open[&center].resources.capacity(wheat, 1., None), 20.);

        AdminStateTable::set_contested(&mut world.administrative_state, districts[1], true);
        let mut contested = world.local_economic_inputs(&managed);
        let input = contested.get_mut(&center).unwrap();
        assert_eq!(input.hours, 10.);
        assert_eq!(input.resources.extract(wheat, 20., 1., None), 10.);

        // A larger contested workforce still removes only its own hours; a
        // count of administrative districts cannot approximate this balance.
        let node = world.administrative_market_book.as_mut().unwrap().nodes.get_mut(&center).unwrap();
        node.population.annual_civilian_labor_hours = 14_600;
        node.population.district_hours.insert(districts[1], 10_950);
        let unequal = world.local_economic_inputs(&managed);
        assert_eq!(unequal[&center].hours, 10.);
        assert_eq!(unequal[&center].resources.capacity(wheat, 1., None), 10.);

        // A headless catchment can include a resource district without an
        // administrative row. Closing every registered district closes that
        // fallback too, rather than leaving its ten unlocated hours operating.
        let fallback = AdminId::from_pixel(545).unwrap();
        let node = world.administrative_market_book.as_mut().unwrap().nodes.get_mut(&center).unwrap();
        let mut slots = node.resources.districts.clone();
        slots.push(Arc::clone(&bootstrap.district_resources.districts[&fallback]));
        node.resources = Arc::new(Catchment::from(slots));
        node.population.annual_civilian_labor_hours = 18_250;
        AdminStateTable::set_contested(&mut world.administrative_state, districts[0], true);
        let stopped = world.local_economic_inputs(&managed);
        assert_eq!(stopped[&center].hours, 0.);
        assert_eq!(stopped[&center].resources.capacity(wheat, 1., None), 0.);
        AdminStateTable::set_contested(&mut world.administrative_state, districts[0], false);
        let reopened = world.local_economic_inputs(&managed);
        assert_eq!(reopened[&center].hours, 20.);
        assert_eq!(reopened[&center].resources.capacity(wheat, 1., None), 20.);
    }
}
