//! Distribute the existing annual home basket across usable evenings.
//! Failure to run a particular shift never transfers its demand to another.
use super::twilight;
use crate::calendar::{date_at_day, year_start_day};
use crate::formal_population::households::DEMAND_YEAR_DAYS;
use std::sync::OnceLock;

pub(crate) const CUTOFF: u32 = 23 * 60;

// The argument is the civil day of the evening, not the closing midnight.
pub(crate) fn start(evening: i64) -> u32 {
    twilight(evening, true).max(16 * 60)
}

fn minutes(evening: i64) -> u32 {
    CUTOFF.saturating_sub(start(evening))
}

pub(crate) fn daily_factor(evening: i64) -> f64 {
    if evening < 0 { return 0.; }
    let today = minutes(evening);
    if today == 0 { return 0.; }
    let year = date_at_day(evening).0;
    let first = year_start_day(year) - year_start_day(1900);
    let next = year_start_day(year + 1) - year_start_day(1900);
    // Paris twilight depends only on the ordinal within the civil year.
    // Compute one denominator per calendar length, never per bid or class.
    static COMMON: OnceLock<u32> = OnceLock::new();
    static LEAP: OnceLock<u32> = OnceLock::new();
    let sum = if next - first == 366 { &LEAP } else { &COMMON };
    let year_minutes = *sum.get_or_init(|| (first..next).map(minutes).sum());
    if year_minutes == 0 { return 0.; }
    DEMAND_YEAR_DAYS * f64::from(today) / f64::from(year_minutes)
}
