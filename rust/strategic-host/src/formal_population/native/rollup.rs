//! Background residents are fungible within one source cohort. Keep the
//! opening definitions authoritative and carry counts, never a second census.
use super::*;

// Single-year ages preserve the exact cohort IDs used by labor, fertility,
// migration and service. The last slot is the open-ended 125+ group.
const OLDEST: usize = 125;
const EPOCH: i64 = 1900;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PoolBase {
    ages: Vec<u64>,
    departures: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    male_ages: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    female_ages: Vec<u64>,
}

impl PoolBase {
    fn ages_for(&mut self, sex: Option<CohortSex>) -> &mut Vec<u64> {
        match sex {
            None => &mut self.ages,
            Some(CohortSex::Male) => &mut self.male_ages,
            Some(CohortSex::Female) => &mut self.female_ages,
        }
    }

    fn cohorts(&self) -> [(Option<CohortSex>, &Vec<u64>); 3] {
        [(None, &self.ages), (Some(CohortSex::Male), &self.male_ages),
            (Some(CohortSex::Female), &self.female_ages)]
    }
}

type PopulationCell = (String, Option<CohortId>);
type Counts = BTreeMap<PopulationCell, [u64; 3]>;
type Births = BTreeMap<i64, (i64, BTreeMap<String, u64>)>;
type BinaryBirths = BTreeMap<(String, i64), [u64; 2]>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rollup {
    pub(super) events: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_year: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pools: BTreeMap<String, PoolBase>,
    // v1 input. New closes absorb all years into resident counts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    births: Births,
    // Deaths, inward transfers and outward transfers. Gross outflow matters
    // for the surviving share of the opening social distribution.
    #[serde(with = "cells")]
    counts: Counts,
    // Gross departures on intermediate legs of a named person's old moves.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    intermediate_outflow: BTreeMap<String, u64>,
    pub(super) migration: BTreeMap<i64, Vec<(String, String, u64)>>,
    pub(super) daily: BTreeMap<String, BTreeMap<i64, (u64, u64)>>,
}

mod cells {
    use super::*;
    pub(super) fn serialize<S: serde::Serializer>(map: &Counts, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(map.iter())
    }
    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Counts, D::Error> {
        let rows = Vec::<(PopulationCell, [u64; 3])>::deserialize(d)?;
        let mut map = Counts::new();
        for (k, v) in rows {
            if map.insert(k, v).is_some() {
                return Err(serde::de::Error::custom("duplicate population cell"));
            }
        }
        Ok(map)
    }
}

fn year(minute: i64) -> io::Result<i64> {
    let mut clock = GameClock::default();
    clock.advance_minutes(minute)?;
    Ok(clock.current_date().year)
}

fn slot(current: i64, born: i64) -> usize {
    (current - born).min(OLDEST as i64) as usize
}

impl Rollup {
    fn absorb(&mut self, current: i64, classified: bool, binary_births: BinaryBirths) -> io::Result<()> {
        let bad = || invalid("invalid population base");
        let previous = self.base_year.unwrap_or(current);
        if previous > current { return Err(bad()); }
        if classified && current > previous {
            for pool in self.pools.values_mut() {
                for (sex, _) in SIMULATION_BIRTH_SOURCES {
                    let ages = pool.ages_for(sex);
                    if ages.is_empty() { continue; }
                    let old = std::mem::replace(ages, vec![0; OLDEST+1]);
                    for (age, n) in old.into_iter().enumerate() {
                        ages[slot(current, previous - age as i64)] += n;
                    }
                }
            }
        }
        self.base_year = Some(current);
        for (born, (_, births)) in std::mem::take(&mut self.births) {
            for (unit, n) in births {
                let pool = self.pools.entry(unit).or_default();
                pool.ages.resize(OLDEST+1, 0);
                pool.ages[if classified { slot(current, born) } else { 0 }] += n;
            }
        }
        for ((unit, born), counts) in binary_births {
            if !classified { return Err(bad()); }
            let pool = self.pools.entry(unit).or_default();
            for (sex, n) in [(CohortSex::Male, counts[0]), (CohortSex::Female, counts[1])] {
                if n == 0 { continue; }
                let ages = pool.ages_for(Some(sex));
                ages.resize(OLDEST+1, 0);
                ages[slot(current, born)] += n;
            }
        }
        // Source census cells have a fixed catalogue. Only simulation cells
        // introduce new year keys. Keep their net residents and gross exits.
        let mut generated = Vec::new();
        self.counts.retain(|(unit, cohort), counts| {
            let Some((id, sex)) = cohort.as_ref().and_then(|id| simulation_birth_source(id).map(|sex| (id, sex))) else {
                return true;
            };
            generated.push((unit.clone(), id.clone(), sex, *counts));
            false
        });
        for (unit, id, sex, [dead, incoming, outgoing]) in generated {
            let born = id.record().parse::<i64>().map_err(|_| bad())?;
            let pool = self.pools.entry(unit).or_default();
            let ages = pool.ages_for(sex);
            ages.resize(OLDEST+1, 0);
            let n = &mut ages[slot(current, born)];
            let removed = dead.checked_add(outgoing).ok_or_else(bad)?;
            *n = n.checked_add(incoming).and_then(|x| x.checked_sub(removed)).ok_or_else(bad)?;
            pool.departures = pool.departures.checked_add(removed).ok_or_else(bad)?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(super) struct Pruning {
    today: i64,
    end: usize,
    routes: BTreeMap<String, (usize, usize, String, bool)>,
    births: Births,
    binary_births: BinaryBirths,
    daily: BTreeMap<(String, i64), (u64, u64)>,
}

impl Population {
    pub(crate) fn prepare_population_pruning(&mut self, today: i64) -> io::Result<()> {
        let history = &mut self.history;
        let mut routes = BTreeMap::new();
        for (i, event) in history.journal.iter().enumerate() {
            if event.minute / MINUTES_PER_DAY >= today - 30 {
                break;
            }
            if let Change::Move { person, destination } = &event.change {
                let path = routes
                    .entry(person.clone())
                    .or_insert_with(|| (i, i, history.named_event_origins[&i].clone(), false));
                path.1 = i;
                path.3 = path.2 != *destination;
            }
        }
        // Only expired rows can contribute. A legacy rollup may still carry
        // births awaiting absorption. Do not publish these counts mid-day.
        let mut births = history.rollup.as_ref().map(|r| r.births.clone()).unwrap_or_default();
        let mut binary_births = BinaryBirths::new();
        let mut daily = BTreeMap::<_, (u64, u64)>::new();
        let mut birth_year = None;
        let end = history.journal.partition_point(|e| e.minute / MINUTES_PER_DAY < today - 1);
        for event in &history.journal[..end] {
            let day = event.minute / MINUTES_PER_DAY;
            match &event.change {
                Change::AnonymousBirths { unit, members, male_members } => {
                    let born = match birth_year {
                        Some((prior, y)) if prior == day => y,
                        _ => year(event.minute)?,
                    };
                    birth_year = Some((day, born));
                    if let Some(male) = male_members {
                        let counts = binary_births.entry((unit.clone(), born)).or_default();
                        counts[0] += male;
                        counts[1] += members - male;
                    } else {
                        let (_, pools) = births.entry(born).or_insert_with(|| (event.minute, BTreeMap::new()));
                        *pools.entry(unit.clone()).or_default() += members;
                    }
                    daily.entry((unit.clone(), day)).or_default().0 += members;
                }
                Change::AnonymousDeaths { unit, members, .. } => {
                    daily.entry((unit.clone(), day)).or_default().1 += members;
                }
                _ => {}
            }
        }
        history.pruning = Some(Pruning { today, end, routes, births, binary_births, daily });
        Ok(())
    }

    pub(crate) fn close_population_history(&mut self, today: i64) -> io::Result<()> {
        if today < 2 {
            return Ok(());
        }
        let end = self.history.journal.partition_point(|e| e.minute / MINUTES_PER_DAY < today - 1);
        if self.history.pruning.as_ref().is_none_or(|p| p.today != today || p.end != end) {
            self.prepare_population_pruning(today)?;
        }
        let current = year(today * MINUTES_PER_DAY)?;
        let classified = self.opening_version().is_some_and(|v| v >= 2);
        let history = &mut self.history;
        let roll = history.rollup.get_or_insert_with(Default::default);
        let mut origins = BTreeMap::new();
        let mut kept = Vec::with_capacity(history.journal.len() - end);
        // Keep one net relocation per person before the 31-day reporting window.
        // Preserve identity creation and death, including the original minute.
        let Pruning { routes, births, binary_births, daily, .. } = history.pruning.take().expect("prepared above");
        roll.births = births;
        for ((unit, day), (born, dead)) in daily {
            let counts = roll.daily.entry(unit).or_default().entry(day).or_default();
            counts.0 += born;
            counts.1 += dead;
        }
        for (i, event) in std::mem::take(&mut history.journal).into_iter().enumerate() {
            let day = event.minute / MINUTES_PER_DAY;
            match &event.change {
                Change::Move { person, .. } if day < today - 30 => {
                    let (first, last, start, moved) = &routes[person];
                    let source = history.named_event_origins.remove(&i).unwrap();
                    if (i != *first || !*moved) && history.social_outflow.contains_key(&source) {
                        *roll.intermediate_outflow.entry(source).or_default() += 1;
                    }
                    if i == *last && *moved {
                        origins.insert(kept.len(), start.clone());
                        kept.push(event);
                        continue;
                    }
                }
                Change::AnonymousBirths { .. } if i < end => {} // included in the prepared totals
                Change::AnonymousDeaths { unit, cohort, members } if i < end => {
                    roll.counts.entry((unit.clone(), cohort.clone())).or_default()[0] += members;
                }
                Change::Transfer { source, destination, cohort, members } if day < today - 1 => {
                    roll.migration.entry(day).or_default().push((source.clone(), destination.clone(), *members));
                    roll.counts.entry((source.clone(), cohort.clone())).or_default()[2] += members;
                    roll.counts.entry((destination.clone(), cohort.clone())).or_default()[1] += members;
                }
                _ => {
                    if let Some(origin) = history.named_event_origins.remove(&i) {
                        origins.insert(kept.len(), origin);
                    }
                    kept.push(event);
                    continue;
                }
            }
            roll.events += 1;
        }
        roll.absorb(current, classified, binary_births)?;
        roll.migration.retain(|&day, _| day >= today - 30);
        roll.daily.retain(|_, days| {
            while days.first_key_value().is_some_and(|(&day, _)| day < today - 30) {
                days.pop_first();
            }
            !days.is_empty()
        });
        history.named_event_origins = origins;
        history.journal = kept;
        if roll.events == 0 {
            history.rollup = None;
        }
        Ok(())
    }

    // Re-key only cohorts passing into the open age group. The caller
    // applies the same remapping to service and in-flight reservations.
    pub(crate) fn fold_oldest(&mut self, current: i64) -> BTreeMap<CohortId, CohortId> {
        let mut changes = BTreeMap::new();
        let last = current - OLDEST as i64;
        if last <= EPOCH { return changes; }
        self.cohort_definitions.retain(|id, _| {
            let Some(sex) = simulation_birth_source(id) else { return true; };
            let oldest = simulation_birth_id(EPOCH, sex);
            if id == &oldest || !id.record().parse::<i64>().is_ok_and(|y| y <= last) { return true; }
            changes.insert(id.clone(), oldest);
            false
        });
        for (sex, _) in SIMULATION_BIRTH_SOURCES {
            let oldest = simulation_birth_id(EPOCH, sex);
            if self.cohort_definitions.contains_key(&oldest) || changes.values().any(|id| id == &oldest) {
                self.cohort_definitions.insert(oldest, simulation_definition(EPOCH, last, sex));
            }
        }
        if changes.is_empty() { return changes; }
        for groups in self.cohorts.values_mut() {
            for (id, oldest) in &changes {
                if let Some(n) = groups.remove(id) {
                    *groups.entry(oldest.clone()).or_default() += n;
                }
            }
        }
        for id in self.named_cohorts.values_mut() {
            if let Some(oldest) = changes.get(id) { *id = oldest.clone(); }
        }
        for event in &mut self.history.journal {
            match &mut event.change {
                Change::Materialize { cohort: Some(id), .. } | Change::Transfer { cohort: Some(id), .. }
                | Change::AnonymousDeaths { cohort: Some(id), .. } => {
                    if let Some(oldest) = changes.get(id) { *id = oldest.clone(); }
                }
                _ => {}
            }
        }
        changes
    }

    fn restore_births(&mut self, unit: &str, members: u64, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute,
            change: Change::AnonymousBirths { unit: unit.into(), members, male_members: None },
        })?;
        self.history.journal.pop();
        Ok(())
    }

    pub(super) fn restore_rollup(&mut self, roll: Rollup, minute: i64) -> io::Result<()> {
        let today = minute / MINUTES_PER_DAY;
        let bad = || invalid("invalid population carry");
        if roll.events == 0
            || roll.events > usize::MAX / 2
            || roll.daily.iter().any(|(place, days)| {
                !self.pools.contains_key(place)
                    || days.iter().any(|(&day, &(b, d))| {
                        !(0.max(today - 30)..today).contains(&day) || b > MAX_POPULATION || d > MAX_POPULATION
                    })
            })
        {
            return Err(bad());
        }
        if roll.migration.iter().any(|(&day, rows)| {
            !(0.max(today - 30)..today).contains(&day)
                || rows.iter().any(|(from, to, n)| {
                    self.check_destination(from, to).is_err()
                        || !self.pools.contains_key(from)
                        || !(1..=MAX_POPULATION).contains(n)
                })
        }) {
            return Err(bad());
        }
        if let Some(current) = roll.base_year {
            let classified = self.opening_version().is_some_and(|v| v >= 2);
            if !(EPOCH..=year(minute)?).contains(&current) || !roll.births.is_empty()
                || roll.counts.keys().any(|(_, id)| id.as_ref().is_some_and(is_simulation_birth)) {
                return Err(bad());
            }
            for (unit, pool) in &roll.pools {
                if !self.pools.contains_key(unit)
                    || pool.departures > (roll.events as u64).saturating_mul(MAX_POPULATION) {
                    return Err(bad());
                }
                let binary = !pool.male_ages.is_empty() || !pool.female_ages.is_empty();
                if (!binary && pool.ages.len() != OLDEST+1) || (binary && !classified) {
                    return Err(bad());
                }
                for (sex, ages) in pool.cohorts() {
                    if ages.is_empty() { continue; }
                    if ages.len() != OLDEST+1 { return Err(bad()); }
                    for (age, &n) in ages.iter().enumerate() {
                        if n == 0 { continue; }
                        let born = current - age as i64;
                        if born < EPOCH || (!classified && age != 0) { return Err(bad()); }
                        self.add_population(unit, n)?;
                        if classified {
                            let first = if age == OLDEST { EPOCH } else { born };
                            let id = simulation_birth_id(first, sex);
                            self.cohort_definitions.entry(id.clone()).or_insert(simulation_definition(first, born, sex));
                            self.add_cohort_members(unit, &id, n);
                        }
                    }
                }
                if pool.departures > 0 && self.opening.as_ref().is_some_and(|o|
                    o.social.regions.contains_key(unit) || o.social.aggregate_members.contains(unit)) {
                    self.history.social_outflow.insert(unit.clone(), pool.departures);
                }
            }
        } else if !roll.pools.is_empty() { return Err(bad()); }
        for (&y, (when, births)) in &roll.births {
            if !(0..today * MINUTES_PER_DAY).contains(when) || year(*when)? != y {
                return Err(bad());
            }
            for (unit, &count) in births {
                self.restore_births(unit, count, *when)?;
            }
        }
        let mut transfers = BTreeMap::new();
        for ((unit, cohort), &[_, incoming, outgoing]) in &roll.counts {
            if !self.pools.contains_key(unit)
                || cohort.as_ref().is_some_and(|id| !self.cohort_definitions.contains_key(id))
            {
                return Err(bad());
            }
            *transfers.entry(cohort).or_insert(0i128) += i128::from(incoming) - i128::from(outgoing);
            if incoming > 0 {
                self.add_population(unit, incoming)?;
                if let Some(id) = cohort {
                    self.add_cohort_members(unit, id, incoming);
                }
            }
        }
        if transfers.values().any(|&net| net != 0) {
            return Err(bad());
        }
        for ((unit, cohort), &[deaths, _, outgoing]) in &roll.counts {
            let n = deaths.checked_add(outgoing).ok_or_else(bad)?;
            if n == 0 {
                continue;
            }
            self.check_background(unit, cohort.as_ref(), n)?;
            if let Some(id) = cohort {
                self.remove_cohort_members(unit, id, n);
            }
            self.change_total(unit, n, false);
            self.global_total -= n;
        }
        for (unit, &n) in &roll.intermediate_outflow {
            if !self.pools.contains_key(unit) || n == 0 || n > roll.events as u64 {
                return Err(bad());
            }
            *self.history.social_outflow.entry(unit.clone()).or_default() += n;
        }
        self.history.rollup = Some(roll);
        Ok(())
    }
}
