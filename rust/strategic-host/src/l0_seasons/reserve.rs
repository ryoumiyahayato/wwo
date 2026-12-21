//! Calendar targets do not own grain or credit. Only actual settlement can fill one.
use crate::calendar::{date_at_day, month_length};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Horizon {
    pub days: u16,
    pub stocking: bool,
}
impl Horizon {
    pub fn combine(self, other: Self) -> Self {
        Self { days: self.days.max(other.days), stocking: self.stocking || other.stocking }
    }
}

pub(crate) fn cereal(good: &str) -> bool { matches!(good, "wheat" | "rye" | "rice" | "maize") }

/// Count civil days, jumping across monthly navigation/harvest windows. No future yields.
pub(crate) fn horizon(day: i64, open: impl Fn(i64) -> bool, lead: u16) -> Horizon {
    let mut elapsed = 0u16;
    let mut closed = 0u16;
    let initial_open = open(day);
    while elapsed < 730 {
        let d = day + i64::from(elapsed);
        let is_open = open(d);
        if is_open && closed > 0 {
            return Horizon { days: closed, stocking: initial_open };
        }
        if !is_open && elapsed > lead && closed == 0 { break; }
        let (year, month, dom) = date_at_day(d);
        let span = (month_length(year.rem_euclid(400) as i32, month) + 1 - dom) as u16;
        if !is_open { closed += span; }
        elapsed += span;
        if is_open && elapsed > lead && closed == 0 { break; }
    }
    // Permanently inaccessible is not a finite winter restocking interval.
    Horizon::default()
}
