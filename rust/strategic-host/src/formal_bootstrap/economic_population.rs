use super::{GameClock, InitialWorld};
mod mobility;
mod development;
mod sanitation;
use rayon::prelude::*;
use std::{collections::BTreeMap, io};

// All three scenario rates use a 30-day exposure; each pool keeps its own
// fractional person per cause, including the last fraction in a legacy slot.
fn daily_vitals(exposure: u64, monthly: [f64; 3], carry: &mut [f64; 3]) -> [u64; 3] {
    std::array::from_fn(|i| {
        let rate = monthly[i] / 30.;
        let expected = exposure as f64 * rate + carry[i];
        carry[i] = expected.fract();
        expected.floor() as u64
    })
}

pub(super) struct Exposure {
    groups: Vec<(Option<crate::formal_population::CohortId>, u64)>,
    mothers: f64,
    available: u64,
}
pub(super) type ExposurePlan = ((i64, usize, u64, u64), Vec<(String, Exposure)>);

impl InitialWorld {
    #[cfg(test)]
    pub(super) fn start_crops_in_september(&mut self) {
        // Day zero represents September 15, 1900 for crops only.
        self.crop_day_offset = 257;
    }

    fn crop_calendar_day(&self, day: i64) -> i64 {
        #[cfg(test)]
        let day = day + self.crop_day_offset;
        day
    }

    /// Harvest conditions on a zero-based simulation day, for active crop sites only.
    pub fn district_crop_day(
        &self,
        district: crate::administrative::AdminId,
        day: i64,
    ) -> Option<crate::l0_seasons::CropDay> {
        self.district_resources.districts.get(&district)?.crop_day(self.crop_calendar_day(day))
    }

    fn exposure_stamp(&self, boundary: GameClock) -> (i64, usize, u64, u64) {
        (boundary.current_day(), self.population.journal_revision(), self.service.cohort_revision(), self.migration.revision)
    }

    pub(super) fn prepare_exposure(&mut self, boundary: GameClock) {
        let Some(book) = &self.administrative_market_book else { return };
        let pools: Vec<_> = book.pool_markets.keys().collect();
        let rows = pools.into_par_iter().map(|pool| (pool.clone(), self.pool_exposure(pool, boundary))).collect();
        self.intraday.exposure = Some((self.exposure_stamp(boundary), rows));
    }

    fn pool_exposure(&self, pool: &str, boundary: GameClock) -> Exposure {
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
        Exposure { groups, mothers, available }
    }

    pub(super) fn local_economic_inputs(
        &mut self,
        managed: &BTreeMap<String, u64>,
    ) -> BTreeMap<String, crate::formal_macro::LocalInputs> {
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
            .par_iter()
            .map(|(id, node)| {
                let shares = self.customs_shares(&node.unit, id.strip_prefix("market:center:"));
                let count = shares.values().sum::<i64>().max(1) as f64;
                let mut tech = Productivity::default();
                for (owner, n) in shares {
                    let Some(owner) = owner else { continue };
                    let weight = n as f64 / count / 10_000.;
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
                // Midnight settlement advances the world clock only after production.
                let mut resources = crate::formal_macro::resources::ResourceDay::new(
                    self.crop_calendar_day(self.clock.current_day()), &node.resources,
                    pop.annual_civilian_labor_hours, share, &pop.district_hours,
                    |district| self.administration().get(district).is_none_or(|s| !s.contested));
                let net = self.transport.network();
                if let Some(station) = id.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))
                    .and_then(|p| self.transport.freight_station(p)) {
                    resources.ice_window = net.grain_ice_window(station, self.clock.current_day());
                }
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

    pub(super) fn settle_population_day(
        &mut self,
        boundary: GameClock,
        protected: &BTreeMap<String, u64>,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>,
    ) -> io::Result<()> {
        let minute = boundary.snapshot().total_minutes;
        let day = boundary.current_day();
        self.review_classes(boundary, inputs)?;
        self.close_municipal_health(boundary);
        // Once per settled day and catchment, not once for each pool sharing it.
        self.macro_economy.settle_household_conditions(inputs);
        let cache = self.intraday.exposure.take().filter(|(stamp, _)| *stamp == self.exposure_stamp(boundary));
        let book = self.administrative_market_book.as_ref().unwrap();
        // Births and deaths only change membership in their own pool. Compute
        // exposure and cohort rounding independently, then post in census order.
        let mut prepared = cache.map(|(_, rows)| rows.into_iter());
        let pools: Vec<_> = book.pool_markets.iter().map(|(pool, center)| {
            let cached = prepared.as_mut().and_then(|rows| rows.next())
                .filter(|(id, _)| id == pool).map(|(_, e)| e);
            (pool, center, cached)
        }).collect();
        let changes: Vec<_> = pools.into_par_iter().map(|(pool, center, cached)| {
            let node = &self.macro_economy.local[center];
            let external = protected.get(&node.unit).copied().unwrap_or(0);
            let Exposure { groups, mothers, available } = cached.unwrap_or_else(|| self.pool_exposure(pool, boundary));
            let exposure = available.saturating_sub(external);
            // Monthly scenario rates. Persistent undernutrition suppresses births and elevates mortality.
            let rates = book.local_rates(pool, center, exposure, |center| {
                let node = &self.macro_economy.local[center];
                let health = 1. + inputs[center].technology.health;
                let pop = &book.nodes[center].population;
                // The municipal notice models the urban service queue, not
                // every rural resident in its larger trading catchment.
                let urban = pop.urban_residents.min(pop.residents) as f64 / pop.residents.max(1) as f64;
                [
                    0.14 * mothers / available.max(1) as f64 * 30. / 365.
                        * node.fertility_food_factor(),
                    0.023 * 30. / 365. / health + urban * node.civic_health.monthly_excess(),
                    node.monthly_famine_excess() / health,
                ]
            });
            let account = book.settlement_market(pool).expect("registered census pool");
            let mut carry = self.macro_economy.local[account].demographic_remainders
                .get(pool).copied().unwrap_or_default();
            let [births, natural, famine] = daily_vitals(exposure, rates, &mut carry);
            let deaths = (natural + famine).min(exposure);
            // Rotate the rounding point through [0, available) so that a small
            // daily loss does not always fall on the last (often newborn) cohort.
            let offset = (u128::from((day as u64).reverse_bits()) * u128::from(available)) >> 64;
            let mut covered = 0u64;
            let mut removed = 0u64;
            let mut losses = Vec::new();
            for (id, n) in groups {
                covered += n;
                let target = ((u128::from(deaths) * u128::from(covered) + offset)
                    / u128::from(available.max(1))) as u64;
                let loss = target - removed;
                if loss > 0 {
                    losses.push((id, loss));
                    removed += loss;
                }
            }
            (pool, center, account, carry, losses, births, deaths.saturating_sub(natural))
        }).collect();
        for (pool, center, account, carry, losses, births, famine) in changes {
            self.macro_economy.local.get_mut(account).unwrap().demographic_remainders.insert(pool.clone(), carry);
            for (id, loss) in losses {
                match id {
                    Some(id) => self.population.record_cohort_deaths(pool, &id, loss, minute)?,
                    None => self.population.record_anonymous_deaths(pool, loss, minute)?,
                }
            }
            if births > 0 {
                self.population
                    .record_anonymous_births(pool, births, minute)?;
            }
            self.macro_economy.local.get_mut(center).unwrap().famine_deaths += famine;
        }
        Ok(())
    }

    pub(super) fn settle_population_development_day(
        &mut self,
        boundary: GameClock,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>,
    ) {
        // Review after finance and before diplomatic decisions. The consumed
        // basket and work performed still come from the already-closed shift.
        let day = boundary.current_day();
        let due = self.population.begin_ethos_review_slots(day);
        if !due.is_empty() {
            self.review_regional_ethos(inputs, due);
        }
        self.advance_population_development(boundary, inputs);
    }

    fn review_regional_ethos(&mut self, inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>, due: std::ops::Range<u8>) {
        use crate::{formal_population::ethos::{Bp, EthosGeography, RegionalEthosRule, regional_review_slot}, resource_geography::district_natural_traits};
        let book = self.administrative_market_book.as_ref().expect("opening markets");
        let industrial = |center: &str| {
            let node = self.macro_economy.local.get(center)?;
            let input = inputs.get(center)?;
            if !input.hours.is_finite() || !node.plant_hours.is_finite() { return None; }
            // Import the day's settled observations as whole worker-hours;
            // all weighting and assimilation after this boundary are integer.
            let hours = input.hours.round() as u64;
            let plant = node.plant_hours.round() as u64;
            Bp::share(plant, hours)
        };
        for (pool, center) in &book.pool_markets {
            if !due.contains(&regional_review_slot(pool)) { continue; }
            let residents = self.population.resident_pool(pool).unwrap_or_default();
            if residents == 0 { continue; }
            let [urban_share, literacy_share] = self.population.ethos_social_shares(pool);
            let portions = book.resident_portions(pool, center, residents, self.population.named_in_pool(pool));
            let mut sum = 0_u128;
            let mut has_industry_observation = false;
            for (center, residents, _) in portions {
                let bp = industrial(center.as_str());
                has_industry_observation |= bp.is_some() && residents > 0;
                sum += u128::from(residents) * u128::from(bp.unwrap_or(Bp::NEUTRAL).get());
            }
            let industrial_share = has_industry_observation.then(|| {
                Bp::try_from((sum / u128::from(residents)) as u16).expect("weighted basis points")
            });
            let residents_by_district =
                book.district_resident_portions(pool, center, residents, self.population.named_in_pool(pool));
            let geography = EthosGeography::weighted(residents_by_district.into_iter().filter_map(|(id, n)| {
                Some((district_natural_traits(id)?, n))
            }));
            let target = RegionalEthosRule { urban_share, literacy_share, industrial_share }
                .target_with_geography(geography);
            self.population.review_ethos(pool, &target);
        }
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
    fn daily_vitals_preserve_scenario_rates_and_fractional_balances() {
        let monthly = [0.14 * 0.23 * 30. / 365., 0.023 * 30. / 365., 0.035];
        let initial = [0.27, 0.83, 0.5];
        for residents in [37, 76_123_456] {
            let mut carry = initial;
            let mut counts = [0u64; 3];
            for day in 1..=365 {
                let delta = daily_vitals(residents, monthly, &mut carry);
                for i in 0..3 {
                    counts[i] += delta[i];
                    assert!((0. ..1.).contains(&carry[i]));
                    let expected = initial[i] + residents as f64 * monthly[i] * (day as f64 / 30.);
                    assert_eq!(counts[i], expected.floor() as u64);
                    assert!((carry[i] - expected.fract()).abs() < 1e-7);
                }
            }
        }
    }

    #[test]
    fn daily_vitals_match_f7_and_native_continuation() {
        use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY, formal_save};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let scopes = [Some("united_states_1900"), None, Some("qing_empire")];
        let totals = |world: &InitialWorld| scopes.map(|scope|
            scope.map_or_else(|| world.population.global_total(), |id| world.population.population_total(id).unwrap()));
        let mut previous = totals(&world);
        let mut restored = None;
        let managed = BTreeMap::new();
        for day in 1..=15 {
            world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
            assert_eq!(world.clock.current_day(), day);
            let current = totals(&world);
            for (i, scope) in scopes.iter().enumerate() {
                let rows = world.population.recorded_population_days(*scope, world.clock, 14);
                let row = rows.last().unwrap();
                assert_eq!(row.population, Some(current[i]));
                assert_eq!(previous[i].checked_add_signed(row.net()), row.population);
                assert!(row.births > 0 && row.deaths > 0);
                println!("day={day} {:02}-{:02} {} births={} deaths={} in={} out={} net={:+} total={}",
                    row.date.month, row.date.day, scope.unwrap_or("world"), row.births, row.deaths,
                    row.immigration, row.emigration, row.net(), current[i]);
            }
            previous = current;
            if day == 14 {
                let path = std::env::temp_dir().join(format!("wwo-daily-vitals-{}.json", std::process::id()));
                formal_save::write_native_slot(&path, &world).unwrap();
                let saved = formal_save::read_native_slot(&path, &bootstrap);
                std::fs::remove_file(path).unwrap();
                restored = Some(saved.unwrap());
            } else if let Some(loaded) = &mut restored {
                loaded.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
            }
            if let Some(loaded) = &restored {
                assert_eq!(loaded.clock, world.clock);
                assert!(loaded.population.resident_pools().eq(world.population.resident_pools()));
                assert!(serde_json::to_vec(&world.population.snapshot()).unwrap()
                    == serde_json::to_vec(&loaded.population.snapshot()).unwrap());
                for (id, market) in &world.macro_economy.local {
                    assert_eq!(market.demographic_remainders, loaded.macro_economy.local[id].demographic_remainders);
                    assert_eq!(market.fertility_food_factor(), loaded.macro_economy.local[id].fertility_food_factor());
                }
            }
        }
    }

    #[test]
    fn contested_district_removes_its_labor_once_from_resource_and_total_hours() {
        let bootstrap = three_continent_bootstrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        // Use the September harvest so labor, not the winter crop limit, binds.
        world.clock.advance_minutes(257 * crate::formal_clock::MINUTES_PER_DAY).unwrap();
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
