use super::development::Development;
use super::{social::MobileSocial, ethos::PopulationEthosState, CohortBirthYears, CohortDefinition, CohortId, CohortProvenance, CohortSex, Population, MAX_POPULATION};
use crate::{formal_clock::{GameClock, MINUTES_PER_DAY}, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

mod rollup;
use rollup::Rollup;

const VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PopulationSnapshot {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    classes: BTreeMap<String, [u64; 5]>,
    #[serde(default, skip_serializing_if = "PopulationEthosState::is_empty")]
    ethos: PopulationEthosState,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    mobile_social: BTreeMap<String, MobileSocial>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    development: BTreeMap<String, Development>,
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) opening_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    migrated: Option<MigratedPopulation>,
    journal: Vec<PopulationEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rollup: Option<Rollup>,
}

#[derive(Clone, Default)]
pub(super) struct History {
    pub(super) classes: BTreeMap<String, [u64; 5]>,
    // Derived from the immutable, expired prefix. Never written to a slot.
    pruning: Option<rollup::Pruning>,
    rollup: Option<Rollup>,
    migrated: Option<MigratedPopulation>,
    journal: Vec<PopulationEvent>,
    // Derived during application and save replay. Old journals need no new fields.
    named_event_origins: BTreeMap<usize, String>,
    pub(super) social_outflow: BTreeMap<String, u64>,
    pub(super) mobile_social: BTreeMap<String, MobileSocial>,
    pub(super) development: BTreeMap<String, Development>,
    // Derived from live terms, never serialized or used as payment evidence.
    pub(super) school_sponsors: std::sync::OnceLock<BTreeMap<String, Vec<String>>>,
    pub(super) closed_schools: (i64, BTreeMap<String, Vec<(String, bool)>>),
    pub(super) school_claims: (i64, BTreeMap<String, u64>),
    pub(super) restoring_social: bool,
}

/// Flat native saves recorded final counts and character deaths. Transfers
/// before migration have no source, destination, or time records of their own.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MigratedPopulation {
    totals: BTreeMap<String, u64>,
    deceased: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PopulationEvent {
    minute: i64,
    change: Change,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    AllocateCohort { unit: String, id: CohortId, definition: CohortDefinition, members: u64 },
    Transfer { source: String, destination: String, cohort: Option<CohortId>, members: u64 },
    Materialize { person: String, unit: String, cohort: Option<CohortId> },
    Arrival { person: String, unit: String },
    Move { person: String, destination: String },
    NamedBirth { person: String, unit: String },
    AnonymousBirths {
        unit: String,
        members: u64,
        // Old journals recorded the combined count and used a shared cohort ID.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        male_members: Option<u64>,
    },
    NamedDeath { person: String },
    AnonymousDeaths { unit: String, cohort: Option<CohortId>, members: u64 },
}

pub struct RecordedPopulationDay {
    pub date: crate::formal_clock::CalendarTime,
    pub population: Option<u64>,
    pub births: u64,
    pub deaths: u64,
    pub immigration: u64,
    pub emigration: u64,
    pub journal_covers_day: bool,
}

impl RecordedPopulationDay {
    pub fn net(&self) -> i64 {
        self.births as i64 + self.immigration as i64 - self.deaths as i64 - self.emigration as i64
    }

    // A worldwide view reports gross changes of residence. A selected
    // catchment reports boundary crossings only. Both preserve the same net.
    fn record_move(&mut self, world: bool, from: bool, to: bool, people: u64) {
        if from && (world || !to) { self.emigration += people; }
        if to && (world || !from) { self.immigration += people; }
    }
}

const SIMULATION_BIRTH_SOURCES: [(Option<CohortSex>, &str); 3] = [
    (None, "simulation_births"),
    (Some(CohortSex::Male), "simulation_births_male"),
    (Some(CohortSex::Female), "simulation_births_female"),
];

fn simulation_birth_source(id: &CohortId) -> Option<Option<CohortSex>> {
    SIMULATION_BIRTH_SOURCES.into_iter().find_map(|(sex, source)| (id.source() == source).then_some(sex))
}

pub(super) fn is_simulation_birth(id: &CohortId) -> bool {
    simulation_birth_source(id).is_some()
}

fn simulation_birth_id(year: i64, sex: Option<CohortSex>) -> CohortId {
    let source = SIMULATION_BIRTH_SOURCES.into_iter().find(|(s, _)| *s == sex).unwrap().1;
    CohortId::new(source, year.to_string()).expect("valid generated birth cohort key")
}

fn simulation_definition(earliest: i64, latest: i64, sex: Option<CohortSex>) -> CohortDefinition {
    CohortDefinition {
        provenance: CohortProvenance::Simulation,
        sex,
        birth_years: Some(CohortBirthYears { earliest, latest }),
    }
}

// Physical sex ratio at birth, not an adult census ratio. Vary the rounding
// threshold across sites/days so one birth at a time does not always pick male.
fn male_births(unit: &str, minute: i64, members: u64) -> u64 {
    let phase = unit.bytes().fold(minute as u64 ^ 0xcbf29ce484222325, |h, b|
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    ((u128::from(members) * 105 + u128::from(phase % 205)) / 205) as u64
}

#[cfg(test)]
#[test]
fn birth_statistics_pool_close_rollup_and_migration_gap() -> io::Result<()> {
    let opening = || Population::initialize(BTreeMap::from([("a".into(), 8), ("b".into(), 2)]));
    let mut p = opening();
    p.record_anonymous_births("a", 3, MINUTES_PER_DAY)?;
    p.record_named_birth("person:child", "a", MINUTES_PER_DAY + 1)?;
    p.record_anonymous_births("b", 2, 2 * MINUTES_PER_DAY)?;
    assert_eq!(p.registered_births("a", 1, 2), Some(4));
    assert_eq!(p.registered_births("b", 1, 2), Some(0));
    assert_eq!(p.registered_births("missing", 1, 2), None);
    assert_eq!(p.registered_births("b", 2, 2), None);
    p.close_population_history(5)?;
    let loaded = opening().restore_native(p.snapshot(), 5 * MINUTES_PER_DAY)?;
    assert_eq!(loaded.registered_births("a", 1, 5), Some(4));
    assert_eq!(loaded.registered_births("b", 2, 5), Some(2));
    assert_eq!(loaded.registered_births("a", 1, 32), None);
    let mut migrated = opening().migrate_native(
        BTreeMap::from([("a".into(), 7), ("b".into(), 3)]), std::iter::empty())?;
    assert_eq!(migrated.registered_births("b", 1, 2), None);
    migrated.record_anonymous_births("a", 3, 2 * MINUTES_PER_DAY)?;
    assert_eq!(migrated.registered_births("a", 2, 3), None);
    migrated.close_population_history(5)?;
    assert_eq!(migrated.registered_births("b", 3, 5), Some(0));
    Ok(())
}

impl Population {
    // A local register covers one exact pool, never its statistical children.
    // Only the caller with a delivered schedule may turn Some(0) into a return.
    pub(crate) fn registered_births(&self, pool: &str, day: i64, today: i64) -> Option<u64> {
        self.resident_pool(pool)?;
        if day < 0 || !(1..=30).contains(&(today - day)) { return None; }
        let history = &self.history;
        let journal = &history.journal;
        if self.has_migrated_population_baseline() {
            // The first dated event can fall on the partial migration day.
            let earlier = journal.first().is_some_and(|e| e.minute / MINUTES_PER_DAY < day)
                || history.rollup.as_ref().is_some_and(|r|
                    r.migration.keys().next().is_some_and(|&d| d < day)
                    || r.daily.values().any(|days| days.keys().next().is_some_and(|&d| d < day)));
            if !earlier { return None; }
        }
        let archived = history.rollup.as_ref().and_then(|r| r.daily.get(pool))
            .and_then(|days| days.get(&day)).map_or(0, |&(births, _)| births);
        let start = journal.partition_point(|e| e.minute / MINUTES_PER_DAY < day);
        journal[start..].iter().take_while(|e| e.minute / MINUTES_PER_DAY == day)
            .try_fold(archived, |n, e| n.checked_add(match &e.change {
                Change::NamedBirth { unit, .. } if unit == pool => 1,
                Change::AnonymousBirths { unit, members, .. } if unit == pool => *members,
                _ => 0,
            }))
    }

    // Closed-day registrations for one resident pool. A compacted event
    // is counted in the rollup only, never a second time as a journal row.
    pub(crate) fn registered_deaths(&self,pool:&str,day:i64)->u64 {
        let j=&self.history.journal;
        let start=j.partition_point(|r|r.minute/MINUTES_PER_DAY<day);
        let archived=self.history.rollup.as_ref().and_then(|r|r.daily.get(pool))
            .and_then(|r|r.get(&day)).map_or(0,|pair|pair.1);
        j[start..].iter().take_while(|r|r.minute/MINUTES_PER_DAY==day).enumerate()
            .fold(archived,|n,(i,r)|n+match &r.change {
                Change::NamedDeath{..} if self.history.named_event_origins.get(&(start+i)).is_some_and(|p|p==pool)=>1,
                Change::AnonymousDeaths{unit,members,..} if unit==pool=>*members,
                _=>0
            })
    }

    pub fn journal_revision(&self) -> usize { self.history.journal.len() + self.history.rollup.as_ref().map_or(0, |r| r.events) }

    /// Count crossings in (previous close, close], including midnight arrivals.
    /// Reservations, births, deaths and relocations within the catchment do not cross it.
    pub(crate) fn settled_migration(
        &self, close: i64, in_scope: impl Fn(&str) -> bool,
    ) -> super::RegionalMigration {
        let mut flow = super::RegionalMigration::default();
        for (index, event) in self.history.journal.iter().enumerate().rev() {
            if event.minute <= close - MINUTES_PER_DAY { break; }
            if event.minute > close { continue; }
            let (from, to, members) = match &event.change {
                Change::Arrival { unit, .. } => (false, in_scope(unit), 1),
                Change::Transfer { source, destination, members, .. } =>
                    (in_scope(source), in_scope(destination), *members),
                Change::Move { destination, .. } => (
                    self.history.named_event_origins.get(&index).is_some_and(|p| in_scope(p)),
                    in_scope(destination), 1,
                ),
                _ => continue,
            };
            match (from, to) {
                (true, false) => flow.outgoing += members,
                (false, true) => flow.incoming += members,
                _ => {}
            }
        }
        flow
    }

    /// Reconstruct recent ledger totals from the active population and recorded changes.
    /// The counters cover only recorded events. Claims and internal moves preserve the scope total.
    pub fn recorded_population_days(
        &self, unit: Option<&str>, clock: GameClock, days: i64,
    ) -> Vec<RecordedPopulationDay> {
        let Some(total) = unit.map_or_else(|| Some(self.global_total()), |id| self.population_total(id))
            else { return Vec::new(); };
        let today = clock.current_day();
        let earliest = (today + 1 - days.clamp(1, 31)).max(0);
        // The pre-journal migration has no dates. Keep the series within the journal period.
        let partial = self.has_migrated_population_baseline().then(|| {
            self.history.journal.first().map_or(today, |event| event.minute / MINUTES_PER_DAY)
        });
        let first = earliest.max(partial.unwrap_or(0));
        let mut rows: Vec<_> = (first..=today).map(|day| {
            let mut date = GameClock::default();
            date.advance_minutes(day * MINUTES_PER_DAY).expect("current ledger day");
            RecordedPopulationDay { date: date.current_date(), population: None,
                births: 0, deaths: 0, immigration: 0, emigration: 0,
                journal_covers_day: partial.is_none_or(|partial| day > partial) }
        }).collect();
        let in_scope = |place: &str| unit.is_none_or(|scope| self.pool_in_scope(place, scope));
        for (index, event) in self.history.journal.iter().enumerate().rev() {
            let offset = event.minute / MINUTES_PER_DAY - first;
            if offset < 0 { break; }
            let Some(row) = rows.get_mut(offset as usize) else { continue; };
            let origin = || self.history.named_event_origins.get(&index).is_some_and(|place| in_scope(place));
            match &event.change {
                Change::NamedBirth { unit, .. } if in_scope(unit) => row.births += 1,
                Change::AnonymousBirths { unit, members, .. } if in_scope(unit) => row.births += members,
                Change::NamedDeath { .. } if origin() => row.deaths += 1,
                Change::AnonymousDeaths { unit, members, .. } if in_scope(unit) => row.deaths += members,
                Change::Arrival { unit, .. } if in_scope(unit) => row.immigration += 1,
                Change::Transfer { source, destination, members, .. } => {
                    row.record_move(unit.is_none(), in_scope(source), in_scope(destination), *members);
                }
                Change::Move { destination, .. } => {
                    row.record_move(unit.is_none(), origin(), in_scope(destination), 1);
                }
                _ => {}
            }
        }
        if let Some(roll) = &self.history.rollup {
            for (&day, flows) in &roll.migration {
                if let Some(row) = rows.get_mut((day - first) as usize) {
                    for (source, destination, n) in flows {
                        row.record_move(unit.is_none(), in_scope(source), in_scope(destination), *n);
                    }
                }
            }
            for (place, days) in &roll.daily {
                if !in_scope(place) { continue; }
                for (&day, &(births, deaths)) in days {
                    if let Some(row) = rows.get_mut((day - first) as usize) {
                        row.births += births;
                        row.deaths += deaths;
                    }
                }
            }
        }
        let mut population = Some(total);
        for row in rows.iter_mut().rev() {
            row.population = population;
            population = population.and_then(|total| total.checked_add_signed(-row.net()));
        }
        rows
    }

    pub(super) fn recent_changes<'a>(&'a self, unit: Option<&str>) -> Vec<super::PopulationChange<'a>> {
        self.history.journal.iter().enumerate().rev().filter_map(|(index, event)| {
            let origin = || self.history.named_event_origins.get(&index).map(String::as_str);
            let (kind, source, destination, members, cohort_id) = match &event.change {
                Change::AllocateCohort { unit, id, members, .. } => ("allocate_cohort", Some(unit.as_str()), None, *members, Some(id)),
                Change::Transfer { source, destination, members, cohort } => ("transfer", Some(source.as_str()), Some(destination.as_str()), *members, cohort.as_ref()),
                Change::Materialize { unit, cohort, .. } => ("materialize", Some(unit.as_str()), None, 1, cohort.as_ref()),
                Change::Arrival { unit, .. } => ("arrival", Some(unit.as_str()), None, 1, None),
                Change::Move { destination, .. } => ("move", origin(), Some(destination.as_str()), 1, None),
                Change::NamedBirth { unit, .. } => ("birth", Some(unit.as_str()), None, 1, None),
                Change::AnonymousBirths { unit, members, .. } => ("birth", Some(unit.as_str()), None, *members, None),
                Change::NamedDeath { .. } => ("death", origin(), None, 1, None),
                Change::AnonymousDeaths { unit, cohort, members } => ("death", Some(unit.as_str()), None, *members, cohort.as_ref()),
            };
            unit.is_none_or(|scope| [source, destination].into_iter().flatten().any(|place| {
                self.pool_in_scope(place, scope)
            })).then_some(super::PopulationChange {
                minute: event.minute, kind, unit_id: source, destination, members: Some(members), cohort_id,
            })
        }).take(100).collect()
    }

    pub(super) fn has_migrated_population_baseline(&self) -> bool { self.history.migrated.is_some() }

    pub(crate) fn snapshot(&self) -> PopulationSnapshot {
        PopulationSnapshot {
            classes: self.history.classes.clone(),
            ethos: self.ethos.clone(),
            mobile_social: self.history.mobile_social.clone(),
            development: self.history.development.clone(),
            version: VERSION,
            opening_version: self.opening_version(),
            migrated: self.history.migrated.clone(),
            journal: self.history.journal.clone(),
            rollup: self.history.rollup.clone(),
        }
    }

    pub(crate) fn migrate_native<'a>(
        mut self, totals: BTreeMap<String, u64>, dead: impl Iterator<Item = &'a str>,
    ) -> io::Result<Self> {
        if self.opening.is_some() || self.history.migrated.is_some() || !self.history.journal.is_empty() {
            return Err(invalid("population migration requires an unmodified opening"));
        }
        for person in dead { self.retire_claim(person, None)?; }
        let global = totals.values().try_fold(0u64, |sum, &total| {
            sum.checked_add(total).filter(|&sum| sum <= MAX_POPULATION)
        });
        if totals.keys().ne(self.totals.keys()) || global != Some(self.global_total)
            || self.named_counts.iter().any(|(unit, &named)| totals[unit] < named)
        {
            return Err(invalid("legacy native population disagrees with its opening or mortality"));
        }
        if totals != self.totals || !self.deceased.is_empty() {
            self.history.migrated = Some(MigratedPopulation {
                totals: totals.clone(),
                deceased: self.deceased.keys().cloned().collect(),
            });
        }
        self.pools = totals.clone();
        self.totals = totals;
        Ok(self)
    }

    pub(crate) fn restore_native(mut self, mut snapshot: PopulationSnapshot, minute: i64) -> io::Result<Self> {
        if snapshot.version != VERSION || snapshot.opening_version != self.opening_version() || minute < 0 {
            return Err(invalid("unsupported native population version or clock"));
        }
        if self.history.migrated.is_some() || !self.history.journal.is_empty() {
            return Err(invalid("native population restore requires an unmodified opening"));
        }
        if let Some(migrated) = snapshot.migrated {
            self = self.migrate_native(migrated.totals, migrated.deceased.iter().map(String::as_str))?;
        }
        if let Some(roll) = snapshot.rollup {
            self.restore_rollup(roll, minute)?;
        }
        // Profile state is already a compact snapshot, not a second journal.
        self.history.restoring_social = true;
        for event in snapshot.journal {
            if event.minute > minute { return Err(invalid("population event is beyond the save clock")); }
            self.apply_event(event)?;
        }
        for (pool, counts) in &snapshot.classes {
            let n = counts.iter().map(|&v| u128::from(v)).sum::<u128>();
            if !self.pools.contains_key(pool) || n == 0 || n > u128::from(MAX_POPULATION) {
                return Err(invalid("invalid household class allocation"));
            }
        }
        self.history.classes = snapshot.classes;
        if !self.valid_mobile_social(&snapshot.mobile_social) {
            return Err(invalid("invalid migration social distribution"));
        }
        self.history.mobile_social = snapshot.mobile_social;
        if snapshot.development.iter().any(|(pool, row)| self.resident_pool(pool)
            .is_none_or(|people| !row.valid(minute / MINUTES_PER_DAY, people)))
        {
            return Err(invalid("invalid live population development snapshot"));
        }
        self.history.development = snapshot.development;
        self.history.school_sponsors.take();
        self.history.school_claims = Default::default();
        self.history.closed_schools = Default::default();
        self.history.restoring_social = false;
        if !snapshot.ethos.restore_review_day(minute / MINUTES_PER_DAY)
            || !snapshot.ethos.valid_for(&self.pools) {

            return Err(invalid("invalid residence pool ethos"));
        }
        self.ethos = snapshot.ethos;
        Ok(self)
    }

    pub(crate) fn check_identities<'a>(
        &self, people: impl IntoIterator<Item = (&'a str, bool)>,
    ) -> io::Result<()> {
        let mut seen = BTreeSet::new();
        for (person, alive) in people {
            let matched = if alive { self.named.contains_key(person) } else { self.known_dead(person) };
            if !matched || !seen.insert(person) {
                return Err(invalid("named population claim disagrees with the character roster"));
            }
        }
        if seen.len() != self.named.len() + self.deceased.len() {
            return Err(invalid("population references people absent from the character roster"));
        }
        Ok(())
    }

    /// Bind runtime identity origins to their population journal entries, including deceased identities.
    pub(crate) fn check_runtime_origins<'a>(
        &self, people: impl IntoIterator<Item = (&'a str, &'a str, u16, Option<u32>)>,
    ) -> io::Result<()> {
        let mut origins = BTreeMap::new();
        for (person, unit, birth_year, birth_day) in people {
            if origins.insert(person, (unit, i64::from(birth_year), birth_day)).is_some() {
                return Err(invalid("duplicate runtime population origin"));
            }
        }
        for event in &self.history.journal {
            let (person, unit, cohort, born_day) = match &event.change {
                Change::Materialize { person, unit, cohort } => (person, unit, cohort.as_ref(), None),
                Change::Arrival { person, unit } => (person, unit, None, None),
                Change::NamedBirth { person, unit } => (person, unit, None, Some(event.minute / MINUTES_PER_DAY)),
                _ => continue,
            };
            let (origin_unit, birth_year, birth_day) = origins.remove(person.as_str())
                .ok_or_else(|| invalid("population entry has no runtime identity origin"))?;
            let mut clock = GameClock::default();
            clock.advance_minutes(event.minute)?;
            let event_year = clock.current_date().year;
            if unit.as_str() != origin_unit || born_day != birth_day.map(i64::from) || !(1..=event_year).contains(&birth_year)
                || (born_day.is_some() && birth_year != event_year)
                || cohort.is_some_and(|key| !self.cohort_describes_birth_year(key, birth_year))
            {
                return Err(invalid("runtime identity origin disagrees with its population entry"));
            }
        }
        if !origins.is_empty() {
            return Err(invalid("runtime identity origin has no population entry"));
        }
        Ok(())
    }

    /// Partition available aggregate residents using an explicitly identified source record.
    #[cfg(test)]
    pub(crate) fn alloc_cohort(
        &mut self, unit: &str, id: CohortId, definition: CohortDefinition, members: u64, minute: i64,
    ) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute, change: Change::AllocateCohort { unit: unit.to_owned(), id, definition, members },
        })
    }

    /// Regional responsibility reduces the available unclassified population.
    pub(crate) fn transfer_unmanaged(
        &mut self, source: &str, destination: &str, amount: u64, source_managed_background: u64, minute: i64,
    ) -> io::Result<()> {
        let available = self.unclassified(source)
            .and_then(|total| total.checked_sub(source_managed_background));
        if available.is_none_or(|count| amount > count) {
            return Err(invalid("population transfer exceeds the available unmanaged residents"));
        }
        self.transfer(source, destination, None, amount, minute)
    }

    /// The caller must first account for any obligations attached to the transferred residents.
    #[cfg(test)]
    pub(crate) fn transfer_cohort(
        &mut self, source: &str, destination: &str, id: &CohortId, amount: u64, minute: i64,
    ) -> io::Result<()> {
        self.transfer(source, destination, Some(id.clone()), amount, minute)
    }

    fn transfer(&mut self, source: &str, destination: &str, cohort: Option<CohortId>, members: u64, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent { minute, change: Change::Transfer {
            source: source.to_owned(), destination: destination.to_owned(), cohort, members,
        } })
    }

    /// Post the arrival's atomic cash batch after all population validation and
    /// before applying the already validated population transfer.
    pub(crate) fn transfer_arrival(
        &mut self, source: &str, destination: &str, cohort: Option<&CohortId>,
        members: u64, minute: i64, settle_cash: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        self.apply_event_with_transfer(PopulationEvent { minute, change: Change::Transfer {
            source: source.to_owned(), destination: destination.to_owned(), cohort: cohort.cloned(), members,
        } }, settle_cash)
    }

    /// Claim a person already counted in the source group. Identity creation belongs to the caller.
    pub(crate) fn materialize_person(
        &mut self, person: &str, unit: &str, cohort: Option<&CohortId>, minute: i64,
    ) -> io::Result<()> {
        self.apply_event(PopulationEvent { minute, change: Change::Materialize {
            person: person.to_owned(), unit: unit.to_owned(), cohort: cohort.cloned(),
        } })
    }

    #[cfg(test)]
    pub(crate) fn arrive_person(&mut self, person: &str, unit: &str, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute, change: Change::Arrival { person: person.to_owned(), unit: unit.to_owned() },
        })
    }

    pub(crate) fn move_person(&mut self, person: &str, destination: &str, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute, change: Change::Move { person: person.to_owned(), destination: destination.to_owned() },
        })
    }

    pub(crate) fn record_named_birth(&mut self, person: &str, unit: &str, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute, change: Change::NamedBirth { person: person.to_owned(), unit: unit.to_owned() },
        })
    }

    pub(crate) fn record_anonymous_births(&mut self, unit: &str, members: u64, minute: i64) -> io::Result<()> {
        let male_members = self.opening_version().is_some_and(|version| version >= 2)
            .then(|| male_births(unit, minute, members));
        self.apply_event(PopulationEvent {
            minute, change: Change::AnonymousBirths { unit: unit.to_owned(), members, male_members },
        })
    }

    pub(crate) fn record_death(&mut self, person: &str, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent { minute, change: Change::NamedDeath { person: person.to_owned() } })
    }

    pub(crate) fn record_cohort_deaths(&mut self, unit: &str, id: &CohortId, members: u64, minute: i64) -> io::Result<()> {
        self.record_background_deaths(unit, Some(id.clone()), members, minute)
    }

    pub(crate) fn record_anonymous_deaths(&mut self, unit: &str, members: u64, minute: i64) -> io::Result<()> {
        self.record_background_deaths(unit, None, members, minute)
    }

    fn record_background_deaths(&mut self, unit: &str, cohort: Option<CohortId>, members: u64, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute, change: Change::AnonymousDeaths { unit: unit.to_owned(), cohort, members },
        })
    }

    fn apply_event(&mut self, event: PopulationEvent) -> io::Result<()> {
        self.apply_event_with_transfer(event, || Ok(()))
    }

    fn apply_event_with_transfer(
        &mut self, event: PopulationEvent, settle_cash: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if event.minute < 0 || self.history.journal.last().is_some_and(|last| last.minute > event.minute) {
            return Err(invalid("population event precedes the recorded timeline"));
        }
        let mut named_origin = None;
        match &event.change {
            Change::AllocateCohort { unit, id, definition, members } => {
                if !id.valid() || self.cohort_definitions.contains_key(id) {
                    return Err(invalid("invalid or repeated population cohort source"));
                }
                // Production opening cohorts come from the versioned input.
                // A save journal cannot admit its own source records.
                if !cfg!(test) || definition.provenance != CohortProvenance::Fixture {
                    return Err(invalid("population cohort has no admitted source record"));
                }
                if let Some(years) = definition.birth_years {
                    let mut clock = GameClock::default();
                    clock.advance_minutes(event.minute)?;
                    if years.earliest <= 0 || years.earliest > years.latest || years.latest > clock.current_date().year {
                        return Err(invalid("population cohort has invalid birth years"));
                    }
                }
                self.check_background(unit, None, *members)?;
                self.cohort_definitions.insert(id.clone(), *definition);
                self.add_cohort_members(unit, id, *members);
            }
            Change::Transfer { source, destination, cohort, members } => {
                self.check_background(source, cohort.as_ref(), *members)?;
                self.check_destination(source, destination)?;
                settle_cash()?;
                self.apply_transfer(source, destination, *members, true);
                if let Some(id) = cohort {
                    self.remove_cohort_members(source, id, *members);
                    self.add_cohort_members(destination, id, *members);
                }
            }
            Change::Materialize { person, unit, cohort } => {
                self.check_new_claim(person)?;
                self.check_background(unit, cohort.as_ref(), 1)?;
                if let Some(id) = cohort {
                    self.remove_cohort_members(unit, id, 1);
                    self.named_cohorts.insert(person.clone(), id.clone());
                }
                self.insert_claim(person, unit);
            }
            Change::Move { person, destination } => {
                let source = self.unit_for_person(person).ok_or_else(|| invalid("moving person has no active claim"))?;
                self.check_destination(source, destination)?;
                let source = self.named.insert(person.clone(), destination.clone()).expect("active claim");
                // Named characters have their own identity and literacy;
                // never assign them an anonymous census label in transit.
                self.apply_transfer(&source, destination, 1, false);
                self.subtract_named(&source);
                self.add_named(destination);
                named_origin = Some(source);
            }
            Change::Arrival { person, unit } => {
                self.check_new_claim(person)?;
                self.add_population(unit, 1)?;
                self.ethos.arrive(None, unit, self.pools[unit] - 1, 1);
                self.insert_claim(person, unit);
            }
            Change::NamedBirth { person, unit } => {
                self.check_new_claim(person)?;
                self.add_population(unit, 1)?;
                self.insert_claim(person, unit);
            }
            Change::AnonymousBirths { unit, members, male_members } => {
                let cohort_opening = self.opening_version().is_some_and(|version| version >= 2);
                if male_members.is_some_and(|n| !cohort_opening || n > *members) {
                    return Err(invalid("newborn sex count exceeds cohort births"));
                }
                if cohort_opening {
                    let mut clock = GameClock::default();
                    clock.advance_minutes(event.minute)?;
                    let year = clock.current_date().year;
                    self.add_population(unit, *members)?;
                    let counts = male_members.map_or([*members, 0, 0], |n| [0, n, members - n]);
                    for ((sex, _), count) in SIMULATION_BIRTH_SOURCES.into_iter().zip(counts) {
                        if count == 0 { continue; }
                        let id = simulation_birth_id(year, sex);
                        self.cohort_definitions.entry(id.clone()).or_insert(simulation_definition(year, year, sex));
                        self.add_cohort_members(unit, &id, count);
                    }
                } else {
                    self.add_population(unit, *members)?;
                }
            }
            Change::NamedDeath { person } => {
                named_origin = self.unit_for_person(person).map(str::to_owned);
                self.retire_claim(person, Some(event.minute))?;
            }
            Change::AnonymousDeaths { unit, cohort, members } => {
                self.check_background(unit, cohort.as_ref(), *members)?;
                if let Some(id) = cohort { self.remove_cohort_members(unit, id, *members); }
                self.change_total(unit, *members, false);
                self.global_total -= *members;
            }
        }
        if let Some(origin) = named_origin {
            self.history.named_event_origins.insert(self.history.journal.len(), origin);
        }
        self.history.journal.push(event);
        Ok(())
    }

    fn check_background(&self, unit: &str, cohort: Option<&CohortId>, members: u64) -> io::Result<()> {
        let available = match cohort {
            Some(id) => self.cohort_members(unit, id),
            None => self.unclassified(unit),
        };
        if members == 0 || available.is_none_or(|count| members > count) {
            return Err(invalid("population change exceeds the available background residents"));
        }
        Ok(())
    }

    fn check_destination(&self, source: &str, destination: &str) -> io::Result<()> {
        if source == destination || !self.pools.contains_key(destination) {
            return Err(invalid("population transfer requires a distinct known destination"));
        }
        Ok(())
    }

    fn apply_transfer(&mut self, source: &str, destination: &str, members: u64, anonymous: bool) {
        // Blend before reducing the origin: its profile disappears if the
        // last resident leaves, and a previously empty destination inherits.
        self.ethos.arrive(Some(source), destination, self.pools[destination], members);
        if anonymous { self.transfer_mobile_social(source, destination, members); }
        self.move_school_credentials(source,destination,members);
        self.change_total_inner(source, members, false, !anonymous);
        if self.pools[source] == 0 { self.history.mobile_social.remove(source); }
        self.change_total(destination, members, true);
        self.reset_school_departures(destination);
    }

    fn add_population(&mut self, unit: &str, members: u64) -> io::Result<()> {
        if members == 0 || members > MAX_POPULATION - self.global_total {
            return Err(invalid("population increase exceeds the supported range"));
        }
        if !self.pools.contains_key(unit) { return Err(invalid("unknown population unit")); }
        self.change_total(unit, members, true);
        self.reset_school_departures(unit);
        self.global_total += members;
        Ok(())
    }

    pub(super) fn add_cohort_members(&mut self, unit: &str, id: &CohortId, members: u64) {
        *self.cohorts.entry(unit.to_owned()).or_default().entry(id.clone()).or_default() += members;
    }

    fn remove_cohort_members(&mut self, unit: &str, id: &CohortId, members: u64) {
        let cohorts = self.cohorts.get_mut(unit).expect("validated cohort unit");
        let count = cohorts.get_mut(id).expect("validated cohort");
        *count -= members;
        if *count == 0 { cohorts.remove(id); }
        if cohorts.is_empty() { self.cohorts.remove(unit); }
    }
}
