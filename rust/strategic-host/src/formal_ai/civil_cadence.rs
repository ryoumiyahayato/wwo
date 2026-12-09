//! Voluntary civil decisions and fiscal assessments have independent calendars.
//! A 70-day civil cycle spans gaps of 7, 14, 21 and 28 days exactly once;
//! its stable identity offset is independent of roster order and slot format.
pub(super) const WHEEL_DAYS: usize = 140; // lcm(70-day decisions, 28-day assessments)
const CIVIL_DAYS: usize = 70;

pub(super) fn wheel_slot(day: i64) -> usize {
    (day.rem_euclid(WHEEL_DAYS as i64) as usize + WHEEL_DAYS - 1) % WHEEL_DAYS
}

#[derive(Copy, Clone)]
pub(super) struct CivilCadence(usize);

impl CivilCadence {
    pub(super) fn for_id(id: &str) -> Self {
        // Explicit byte mixing, not a randomized process hasher or a list index.
        let n = id.bytes().fold(0_u64, |acc, b| acc.wrapping_mul(131).wrapping_add(u64::from(b)));
        Self((n % CIVIL_DAYS as u64) as usize)
    }

    pub(super) fn due(self, day: i64) -> bool {
        day > 0 && self.includes(wheel_slot(day))
    }

    fn includes(self, slot: usize) -> bool {
        matches!((slot % CIVIL_DAYS + CIVIL_DAYS - self.0) % CIVIL_DAYS, 0 | 7 | 21 | 42)
    }

    pub(super) fn slots(self) -> impl Iterator<Item = usize> {
        (0..WHEEL_DAYS).filter(move |&slot| self.includes(slot))
    }
}

pub(super) fn fiscal_slots(index: usize, fixed_period: usize) -> impl Iterator<Item = usize> {
    (index % fixed_period..WHEEL_DAYS).step_by(fixed_period)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_gaps_resume_by_day_but_taxes_keep_their_old_dates() {
        use std::collections::BTreeSet;
        let mut schedules = BTreeSet::new();
        for id in ["organization:opening_london_merchant", "organization:gov_british_isles_1900",
                   "organization:gov_country_fra", "runtime:organization:1"] {
            let cadence = CivilCadence::for_id(id);
            assert!(!cadence.due(0));
            let dates: Vec<_> = (1..=420).filter(|&day| cadence.due(day)).collect();
            let gaps: BTreeSet<_> = dates.windows(2).map(|p|p[1]-p[0]).collect();
            assert_eq!(gaps, BTreeSet::from([7,14,21,28]));
            let slots: BTreeSet<_> = cadence.slots().collect();
            assert_eq!(slots.len(),8);
            for cutoff in [1,27,70,139,280,411] {
                let loaded = CivilCadence::for_id(id);
                let after: Vec<_> = (cutoff+1..=420).filter(|&day| loaded.due(day)).collect();
                assert!(after.iter().copied().eq(dates.iter().copied().filter(|&d| d>cutoff)));
            }
            for day in 1..=420 {assert_eq!(cadence.due(day),slots.contains(&wheel_slot(day)));}
            schedules.insert(dates);
        }
        assert!(schedules.len()>1);
        for index in 0..53 {
            let slots: BTreeSet<_> = fiscal_slots(index,28).collect();
            for day in 1..=420 {assert_eq!(slots.contains(&wheel_slot(day)), (day-1)%28==index as i64%28);}
        }
    }
}
