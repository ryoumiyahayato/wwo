use super::{GameClock, InitialWorld};
mod mobility;
mod development;
mod sanitation;
mod indies_lighting;
mod raj_lighting;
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
type Cohort = crate::formal_population::CohortId;
// Stable manifest key, original demographic group, current live class counts.
type VitalBatch = (String, Option<Cohort>, [u64; 5]);
// The expected state makes the population -> manifest hand-off compare-and-set.
type BatchLoss = (String, [u64; 5], [u64; 5]);

fn invalid_vital(pool: &str, message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("migration vital settlement {pool}: {message}"))
}

// A regional responsibility is a count by census root, not a count for each
// market or child pool. There is no per-person/cohort identity in the input.
// Distribute that one count over the ordinary non-serving, non-ticket prefix
// of each group (stable pool/cohort order). Differences use ONE root-wide
// denominator, not separately rounded market, pool and class shares.
#[derive(Clone, Copy)]
struct VitalProtection { quota: u64, capacity: u64, start: u64, end: u64 }

impl VitalProtection {
    fn prefix(&self, position: u64) -> u64 {
        // The staging pass verifies quota <= capacity and the bounds. An
        // empty capacity is possible only for zero quota.
        (u128::from(self.quota) * u128::from(position) / u128::from(self.capacity.max(1))) as u64
    }

    fn protect_groups(&self, pool: &str, groups: &mut [(Option<Cohort>, u64)],
        batches: &[VitalBatch]) -> io::Result<u64>
    {
        if self.quota > self.capacity || self.start > self.end || self.end > self.capacity {
            return Err(invalid_vital(pool, "invalid external responsibility interval"));
        }
        let mut held = BTreeMap::<Option<Cohort>, u64>::new();
        for (_, id, live) in batches {
            let slot = held.entry(id.clone()).or_default();
            for &n in live {
                *slot = slot.checked_add(n).ok_or_else(|| invalid_vital(pool, "booked group overflow"))?;
            }
        }
        let mut cursor = self.start;
        for (id, n) in groups {
            let passengers = held.remove(&*id).unwrap_or(0);
            let ordinary = n.checked_sub(passengers)
                .ok_or_else(|| invalid_vital(pool, "booked group exceeds its own non-serving census"))?;
            let next = cursor.checked_add(ordinary).filter(|&x| x <= self.end)
                .ok_or_else(|| invalid_vital(pool, "invalid ordinary resident interval"))?;
            *n -= self.prefix(next) - self.prefix(cursor);
            cursor = next;
        }
        if cursor != self.end || !held.is_empty() {
            return Err(invalid_vital(pool, "unmatched ordinary resident or manifest group"));
        }
        Ok(self.prefix(self.end) - self.prefix(self.start))
    }
}

// A single census pool, a single ordered exposure axis, a single integer total.
// Each existing cohort is one interval. Subdivide its suffix into stable manifest
// intervals and their five existing classes. Use the same cumulative count T at
// EVERY boundary, never a second mortality rate or fresh rounding of assigned
// deaths. Differences telescope across stayers, manifests, classes and cohorts.
fn partition_vital_deaths(
    pool: &str,
    groups: Vec<(Option<Cohort>, u64)>,
    available: u64,
    deaths: u64,
    day: i64,
    batches: Vec<VitalBatch>,
) -> io::Result<(Vec<(Option<Cohort>, u64)>, Vec<BatchLoss>)> {
    if deaths > available {
        return Err(invalid_vital(pool, "deaths exceed exposure"));
    }
    // Adapter reads only this source's pending entries in strict stable-key order.
    if batches.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
        return Err(invalid_vital(pool, "duplicate or unordered manifest key"));
    }
    let mut by_cohort = BTreeMap::<_, Vec<_>>::new();
    for (key, cohort, live) in batches {
        by_cohort.entry(cohort).or_default().push((key, live));
    }
    let offset = (u128::from((day as u64).reverse_bits()) * u128::from(available)) >> 64;
    let cumulative = |x: u64| -> u64 {
        ((u128::from(deaths) * u128::from(x) + offset) / u128::from(available.max(1))) as u64
    };
    let mut start = 0u64;
    let mut previous = 0;
    let mut census = Vec::new();
    let mut passenger = Vec::new();
    for (id, n) in groups {
        let end = start.checked_add(n)
            .filter(|&end| end <= available)
            .ok_or_else(|| invalid_vital(pool, "invalid cohort exposure interval"))?;
        let through_end = cumulative(end);
        if let Some(rows) = by_cohort.remove(&id) {
            let total = rows.iter().flat_map(|(_, live)| live.iter())
                .try_fold(0u64, |s, &x| s.checked_add(x))
                .filter(|&sum| sum <= n)
                .ok_or_else(|| invalid_vital(pool, "combined manifests exceed their own non-serving cohort"))?;
            let mut edge = end - total;
            let mut count = cumulative(edge);
            for (key, live) in rows {
                let lost = std::array::from_fn(|c| {
                    edge += live[c]; // All manifests/classes together fit this group.
                    let next = cumulative(edge);
                    let delta = next - count;
                    count = next;
                    delta
                });
                if lost != [0; 5] { passenger.push((key, live, lost)); }
            }
        }
        let lost = through_end - previous;
        if lost != 0 { census.push((id, lost)); }
        previous = through_end;
        start = end;
    }
    if start != available || previous != deaths || !by_cohort.is_empty() {
        return Err(invalid_vital(pool, "inconsistent exposure or missing manifest cohort"));
    }
    Ok((census, passenger))
}

// Household classes are a separate marginal, not extra people. The baseline
// reweights the complete class profile whenever a pool changes size. With paid
// manifests present this can round away a known surviving class. Reweight only
// the non-ticket remainder; newborns increase that remainder and never a ticket.
fn origin_classes_after_vitals(
    pool: &str,
    residents: u64,
    prior: [u64; 5],
    held: [u64; 5],
    lost: [u64; 5],
    births: u64,
    deaths: u64,
) -> io::Result<Option<[u64; 5]>> {
    if prior.iter().map(|&n| u128::from(n)).sum::<u128>() != u128::from(residents)
        || (0..5).any(|c| held[c] > prior[c] || lost[c] > held[c])
    {
        return Err(invalid_vital(pool, "paid classes exceed the population's class marginal"));
    }
    let stay = std::array::from_fn::<_, 5, _>(|c| prior[c] - held[c]);
    let live = std::array::from_fn::<_, 5, _>(|c| held[c] - lost[c]);
    let origin_after = residents.checked_sub(deaths).and_then(|n| n.checked_add(births))
        .ok_or_else(|| invalid_vital(pool, "invalid post-vitals census size"))?;
    // A zero class history is not a usable weight vector. Empty pools keep the
    // native baseline's prior history; no saved class floor is needed at zero.
    if origin_after == 0 { return Ok(None); }
    let remainder = origin_after.checked_sub(live.iter().sum())
        .ok_or_else(|| invalid_vital(pool, "live paid classes exceed post-vitals census"))?;
    let weights = if stay == [0; 5] { prior } else { stay };
    // If every former resident booked, only newborns can start a non-ticket
    // population. Use the pool's household profile, not individual parentage.
    let total: u64 = weights.iter().sum();
    if total == 0 { return Err(invalid_vital(pool, "missing household profile")); }
    let mut prefix = 0u64;
    let mut prev = 0;
    Ok(Some(std::array::from_fn(|c| {
        prefix += weights[c];
        let next = (u128::from(prefix) * u128::from(remainder) / u128::from(total)) as u64;
        let value = live[c] + next - prev;
        prev = next;
        value
    })))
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
        // Booking excludes labour and recruitment, not origin vital exposure.
        // A booked resident is already in this census until actual arrival.
        let unclassified = self.population.unclassified(pool).unwrap_or(0);
        let mut mothers = unclassified as f64 * 0.23;
        let mut groups: Vec<_> = self
            .population
            .cohorts_in(pool)
            .map(|(id, definition, n)| {
                let n = n.saturating_sub(self.service.cohort_serving(pool, id));
                mothers +=
                    self.population.reproductive_share(id, definition, boundary) * n as f64;
                (Some(id.clone()), n)
            })
            .collect();
        groups.push((None, unclassified));
        let available: u64 = groups.iter().map(|(_, n)| n).sum();
        Exposure { groups, mothers, available }
    }

    // MEGE, Info MEGE 20, p. 2: 1,641 supplied dwellings in 1896.
    // Neither wired buildings nor non-residential subscribers are households.
    pub(super) fn clichy_connections(&self, book: &super::administration::MarketBook) -> u64 {
        let firm = "firm:paris_clichy_1890";
        if self.enterprise_opening.industry.get(firm).is_some_and(|p|
            !self.enterprises.construction.removed(firm)
                && book.plant_market(p, "") == Some("market:center:place:paris")) {
            1_641
        } else { 0 }
    }

    pub(super) fn apply_clichy_minutes(&self,
        inputs: &mut BTreeMap<String, crate::formal_macro::LocalInputs>) {
        use crate::formal_macro::paris_lighting::{CENTER, residential};
        if !self.economic_opening.industry_clichy_minutes() { return; }
        if let Some(mwh) = inputs.get_mut(CENTER)
            .and_then(|input| input.basket.get_mut("electricity_service")) {
            // The world clock still points to the outgoing day during close.
            // Scale only the already connected household basket, never the
            // public arcs, a factory order, or the opening capital allocation.
            *mwh *= residential::daily_factor(self.clock.current_day());
        }
    }

    pub(super) fn open_local_meters(&mut self, day: i64,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>) -> io::Result<()> {
        if !self.economic_opening.joint_industry_rules() {
            return Ok(());
        }
        let book = self.administrative_market_book.as_ref().expect("opening market book");
        for (id, input) in inputs {
            let pop = &book.nodes[id].population;
            let mut demand = pop.household_demand.get("electricity_service").copied().unwrap_or_default();
            if self.economic_opening.industry_clichy_minutes() && id == crate::formal_macro::paris_lighting::CENTER {
                demand *= crate::formal_macro::paris_lighting::residential::daily_factor(day - 1);
            }
            let node = self.macro_economy.local.get_mut(id).expect("local power center");
            if node.power.as_ref().is_some_and(|power| power.day == day && power.released) {
                return Err(io::Error::other("power already released for this settlement day"));
            }
            // Keep the production book independent of household basket coverage.
            // Imports have already landed. Do not add them to production again.
            if self.economic_opening.industry_registered_stills() {
                node.open_refinery_output(day);
            }
            // Keep the existing three edible-oil baskets and all freight lists.
            // An emptied shelf can still serve a paid pantry. A vacated market
            // retains that pantry, with zero burn until residents return.
            let retail = self.economic_opening.industry_retail_lamps()
                && !matches!(node.unit.as_str(), "qing_empire" | "cshapes_gw_850" | "cshapes_gw_750")
                && node.retail_lamp_register()
                && (input.people > 0. && input.basket.get("kerosene").is_some_and(|q| *q > 0.)
                    || node.seasonal.pantry.contains_key("kerosene"));
            let kerosene_only = self.economic_opening.kerosene_only_checkout(&node.unit) || retail;
            if node.unit == "qing_empire" || (node.unit == "cshapes_gw_850"
                && self.economic_opening.industry_indies_lighting())
                || node.unit == raj_lighting::RAJ && self.economic_opening.industry_raj_lighting()
                || kerosene_only {
                // begin_settlement has already posted intraday and boundary
                // arrivals net of losses. In-transit lots have no stock credit.
                let stock = &node.goods["kerosene"];
                node.lighting_oil = Some(Box::new(crate::formal_macro::LightingOilSettlement {
                    day,
                    residents_in_basket: input.people,
                    base_tonnes: input.basket.get("kerosene").copied().unwrap_or_default(),
                    household_oil: self.economic_opening.donbas_rail().then(Default::default),
                    pre_shift_stock_tonnes: node.bulk_inventory("kerosene"),
                    arrivals_through_boundary_tonnes: stock.imports,
                    ..Default::default()
                }));
                // These markets retain their original kerosene preferences.
                // No edible-oil substitution or credit for non-market light.
                if self.economic_opening.industry_lighting() && !kerosene_only {
                    if let Some(book) = node.lighting_oil.as_mut().and_then(|s| s.household_oil.as_mut()) {
                        book.alternative = Some(Default::default());
                    }
                }
            } else if self.economic_opening.industry_retail_lamps() {
                node.lighting_oil = None;
            }
            node.power = Some(Box::new(crate::formal_macro::LocalPowerSettlement {
                day,
                residential_connection_limit: pop.connected_dwellings.unwrap_or_default(),
                residential_people_by_class: pop.clichy_class_coverage(input.people),
                circuits: self.economic_opening.donbas_rail().then(Default::default),
                potential_mwh: demand * input.people / pop.residents.max(1) as f64,
                connected_mwh: input.basket.get("electricity_service").copied().unwrap_or_default(),
                ..Default::default()
            }));
        }
        Ok(())
    }

    /// None before a successful live V3 checkout or after loading a native save.
    pub fn local_power_settlement(&self, center: &str) -> Option<&crate::formal_macro::LocalPowerSettlement> {
        self.ensure_no_incomplete_day().ok()?;
        self.macro_economy.local.get(center)?.power.as_deref().filter(|p| p.settled)
    }

    /// The checkout is fixed at day close. Outgoing shipments are released
    /// after that checkout and are shown only through the observation minute.
    pub fn local_lighting_oil_settlement(&self, center: &str) -> Option<crate::formal_macro::LightingOilSettlement> {
        self.ensure_no_incomplete_day().ok()?;
        let node = self.macro_economy.local.get(center)?;
        let mut oil = node.lighting_oil.as_deref().filter(|o| o.settled)?.clone();
        let stock = &node.goods["kerosene"];
        oil.observed_minute = self.clock.snapshot().total_minutes;
        oil.dispatches_after_checkout_tonnes = stock.exports;
        oil.observed_stock_tonnes = node.bulk_inventory("kerosene");
        if let Some(households) = &mut oil.household_oil {
            households.observed_tonnes = node.seasonal.pantry.get("kerosene").copied().unwrap_or_default();
        }
        Some(oil)
    }

    pub(super) fn opening_economic_inputs(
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
                                let potential = q * free * pop.background as f64 / pop.residents.max(1) as f64;
                                let quantity = if g == "electricity_service" {
                                    pop.connected_power(potential, pop.background as f64 * free)
                                } else { potential };
                                (g, quantity)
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
        // Reuse the existing stable pool collection. Only nonzero externally
        // managed roots require a capacity prefix. No new world scan, no
        // saved index, no passenger-by-passenger allocation, no reliance on
        // the midpoint of an itinerary or on the traveller's current market.
        let mut root_capacity = BTreeMap::<&str, u64>::new();
        let pools = book.pool_markets.iter().map(|(pool, center)| -> io::Result<_> {
            let mut cached = prepared.as_mut().and_then(|rows| rows.next())
                .filter(|(id, _)| id == pool).map(|(_, e)| e);
            let slice = if protected.is_empty() { None } else {
                let unit = &self.macro_economy.local[center].unit;
                match protected.get_key_value(unit) {
                    Some((unit, &quota)) if quota != 0 => {
                        let raw = cached.get_or_insert_with(|| self.pool_exposure(pool, boundary));
                        let batches = self.migration_vital_batches(pool)?;
                        let booked = batches.iter().flat_map(|(_, _, live)| live.iter())
                            .try_fold(0u64, |sum, &n| sum.checked_add(n))
                            .ok_or_else(|| invalid_vital(pool, "booked population overflow"))?;
                        let ordinary = raw.available.checked_sub(booked)
                            .ok_or_else(|| invalid_vital(pool, "booked residents exceed non-serving census"))?;
                        let entry = root_capacity.entry(unit.as_str()).or_default();
                        let start = *entry;
                        *entry = start.checked_add(ordinary)
                            .ok_or_else(|| invalid_vital(pool, "regional capacity overflow"))?;
                        Some(Box::new((unit.as_str(), quota, start, *entry, batches)))
                    }
                    _ => None,
                }
            };
            Ok((pool, center, cached, slice))
        }).collect::<io::Result<Vec<_>>>()?;
        for (unit, &quota) in protected {
            if quota > root_capacity.get(unit.as_str()).copied().unwrap_or(0) {
                return Err(invalid_vital(unit, "external responsibility exceeds available non-serving non-ticket residents"));
            }
        }
        let changes: Vec<_> = pools.into_par_iter().map(|(pool, center, cached, slice)| {
            let Exposure { mut groups, mothers, available } = cached.unwrap_or_else(|| self.pool_exposure(pool, boundary));
            let (batches, exposure) = match slice {
                Some(slice) => {
                    let (unit, quota, start, end, batches) = *slice;
                    let guard = VitalProtection { quota, capacity: root_capacity[unit], start, end };
                    let excluded = guard.protect_groups(pool, &mut groups, &batches)?;
                    (batches, available - excluded)
                }
                None => (self.migration_vital_batches(pool)?, available),
            };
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
            let deaths = natural.saturating_add(famine).min(exposure);
            let mut held = [0u64; 5];
            for (key, _, live) in &batches {
                if self.migration_vital_has_class_evidence(key) {
                    for (sum, &n) in held.iter_mut().zip(live) {
                        *sum = sum.checked_add(n).ok_or_else(|| invalid_vital(pool, "class census overflow"))?;
                    }
                }
            }
            let (losses, passenger) = partition_vital_deaths(pool, groups, exposure, deaths, day, batches)?;
            let origin_classes = if held != [0; 5] && (births != 0 || deaths != 0) {
                let residents = self.population.resident_pool(pool)
                    .ok_or_else(|| invalid_vital(pool, "missing original census"))?;
                let mut lost = [0u64; 5];
                for (key, _, counts) in &passenger {
                    if self.migration_vital_has_class_evidence(key) {
                        // Each per-class loss is bounded by its checked slot above.
                        for (sum, &n) in lost.iter_mut().zip(counts) { *sum += n; }
                    }
                }
                origin_classes_after_vitals(pool, residents, self.population.market_classes(pool, residents),
                    held, lost, births, deaths)?
            } else { None };
            // Preflight all row changes, finance and any terminal reservation
            // action here, before a single census event or carry is published.
            let plans = passenger.into_iter().map(|(key, expected, lost)|
                self.prepare_migration_vital_losses(&key, expected, lost)
            ).collect::<io::Result<Vec<_>>>()?;
            Ok((pool, center, account, carry, losses, births, deaths.saturating_sub(natural), plans, origin_classes))
        }).collect::<io::Result<Vec<_>>>()?;
        let mut reductions = Vec::new();
        for (pool, center, account, carry, losses, births, famine, passenger, origin_classes) in changes {
            reductions.extend(passenger);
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
            if let Some(classes) = origin_classes {
                self.population.set_market_classes(pool, classes);
            }
            self.macro_economy.local.get_mut(center).unwrap().famine_deaths += famine;
        }
        // No second census event or charge. Manifest and funds change together
        // inside the enclosing day boundary, before the completed day may be saved.
        for plan in reductions { self.commit_migration_vital_losses(plan); }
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

    // Static acceptance fixtures. These exercise the same pure partition used
    // by settle_population_day; they do not invent an alternative simulation.
    #[test]
    fn p114_one_origin_one_death_and_no_stayer_backfill() {
        let batch = || vec![("ticket".into(), None, [10, 0, 0, 0, 0])];
        let (census, loss) = partition_vital_deaths("origin", vec![(None, 100)], 100, 1, 16, batch()).unwrap();
        assert_eq!(census, vec![(None, 1)]);
        assert_eq!(loss, vec![("ticket".into(), [10, 0, 0, 0, 0], [1, 0, 0, 0, 0])]);
        // With the incumbent rotating offset on day 1, the same single death
        // is at home instead. A booked traveller must not be lost in that case.
        let (_, loss) = partition_vital_deaths("origin", vec![(None, 100)], 100, 1, 1, batch()).unwrap();
        assert!(loss.is_empty());
        let mut carry = [0.; 3];
        let rates = [0., 0.023 * 30. / 365., 0.];
        assert_eq!(daily_vitals(15_870, rates, &mut carry), [0, 1, 0]);
        assert!((carry[1] - 0.01 / 365.).abs() < 1e-12);
    }

    #[test]
    fn p114_external_quota_uses_only_ordinary_residents_and_is_shared_by_root() {
        let batch = || vec![("ticket".into(), None, [10, 0, 0, 0, 0])];
        let guard = |quota, capacity, start, end| VitalProtection { quota, capacity, start, end };
        let mut group = vec![(None, 100)];
        let excluded = guard(90, 90, 0, 90).protect_groups("single", &mut group, &batch()).unwrap();
        assert_eq!((excluded, group[0].1), (90, 10));
        let (census, passengers) = partition_vital_deaths("single", group, 10, 1, 1, batch()).unwrap();
        assert_eq!(census, vec![(None, 1)]);
        assert_eq!(passengers[0].2, [1, 0, 0, 0, 0]);
        let mut a = vec![(None, 45)];
        let mut b = vec![(None, 55)]; // 45 ordinary and 10 passengers
        assert_eq!(guard(60, 90, 0, 45).protect_groups("a", &mut a, &[]).unwrap(), 30);
        assert_eq!(guard(60, 90, 45, 90).protect_groups("b", &mut b, &batch()).unwrap(), 30);
        // 15 ordinary + 10 passengers remain exposed in b; day 1's single
        // loss lands in the ordinary prefix, not the ticket suffix.
        let (census, passengers) = partition_vital_deaths("b", b, 25, 1, 1, batch()).unwrap();
        assert_eq!(census, vec![(None, 1)]);
        assert!(passengers.is_empty());
        let mut all = vec![(None, 12)];
        assert_eq!(guard(12, 12, 0, 12).protect_groups("all", &mut all, &[]).unwrap(), 12);
        assert_eq!(all[0].1, 0);
        assert!(guard(91, 90, 0, 90).protect_groups("overlap", &mut [], &[]).is_err());
    }

    #[test]
    fn p114_multi_manifest_disjoint_class_and_cohort_intervals() {
        let batches = vec![
            ("a".into(), None, [3, 2, 0, 0, 0]),
            ("b".into(), None, [2, 4, 0, 0, 0]),
        ];
        let (census, loss) = partition_vital_deaths("origin", vec![(None, 20)], 20, 4, 32, batches.clone()).unwrap();
        assert_eq!(census, vec![(None, 4)]);
        assert_eq!(loss, vec![
            ("a".into(), [3, 2, 0, 0, 0], [1, 0, 0, 0, 0]),
            ("b".into(), [2, 4, 0, 0, 0], [1, 1, 0, 0, 0]),
        ]);
        // One death at home, one in A, two in B. A different cohort cannot
        // top up an overbooked unclassified interval, even when no one dies.
        let other = Cohort::new("fixture", "other").unwrap();
        assert!(partition_vital_deaths("origin", vec![(Some(other), 10), (None, 10)],
            20, 0, 32, batches).is_err());
        let (_, loss) = partition_vital_deaths("origin", vec![(None, 100)], 100, 1, 128,
            vec![("ticket".into(), None, [2, 1, 0, 0, 0])]).unwrap();
        assert_eq!(loss[0].2, [0, 1, 0, 0, 0]);
    }

    #[test]
    fn p114_paid_class_floor_and_origin_newborns() {
        // A naive reweight of 1/100 after a stayer dies would erase class 0.
        let actual = origin_classes_after_vitals("origin", 100, [1, 99, 0, 0, 0],
            [1, 0, 0, 0, 0], [0; 5], 0, 1).unwrap();
        assert_eq!(actual, Some([1, 98, 0, 0, 0]));
        // When all 10 booked, two births enter the source pool only. The
        // row's live count (10) is not an output of the class reweight.
        assert_eq!(origin_classes_after_vitals("origin", 10, [5, 5, 0, 0, 0],
            [5, 5, 0, 0, 0], [0; 5], 2, 0).unwrap(), Some([6, 6, 0, 0, 0]));
    }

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
