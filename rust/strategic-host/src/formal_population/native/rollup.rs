//! Background residents are fungible within one source cohort. Keep the
//! opening definitions authoritative and carry counts, never a second census.
use super::*;

type PopulationCell = (String, Option<CohortId>);
type Counts = BTreeMap<PopulationCell, [u64; 3]>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rollup {
    pub(super) events: usize,
    // First birth minute per calendar year, preserving simulation cohort origin.
    births: BTreeMap<i64, (i64, BTreeMap<String, u64>)>,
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

impl Population {
    pub(crate) fn close_population_history(&mut self, today: i64) -> io::Result<()> {
        if today < 2 {
            return Ok(());
        }
        let history = &mut self.history;
        let roll = history.rollup.get_or_insert_with(Default::default);
        let mut origins = BTreeMap::new();
        let mut kept = Vec::new();
        // Keep one net relocation per person before the 31-day reporting window.
        // Preserve identity creation and death, including the original minute.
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
                Change::AnonymousBirths { unit, members } if day < today - 1 => {
                    let (_, births) =
                        roll.births.entry(year(event.minute)?).or_insert_with(|| (event.minute, BTreeMap::new()));
                    *births.entry(unit.clone()).or_default() += members;
                    roll.daily.entry(unit.clone()).or_default().entry(day).or_default().0 += members;
                }
                Change::AnonymousDeaths { unit, cohort, members } if day < today - 1 => {
                    roll.counts.entry((unit.clone(), cohort.clone())).or_default()[0] += members;
                    roll.daily.entry(unit.clone()).or_default().entry(day).or_default().1 += members;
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
        roll.migration.retain(|&day, _| day >= today - 30);
        roll.daily.retain(|_, days| {
            days.retain(|&day, _| day >= today - 30);
            !days.is_empty()
        });
        history.named_event_origins = origins;
        history.journal = kept;
        if roll.events == 0 {
            history.rollup = None;
        }
        Ok(())
    }

    fn restore_births(&mut self, unit: &str, members: u64, minute: i64) -> io::Result<()> {
        self.apply_event(PopulationEvent {
            minute,
            change: Change::AnonymousBirths { unit: unit.into(), members },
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
