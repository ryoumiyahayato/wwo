//! A municipal service queue, not a pathogen or individual infection model.
use serde::{Deserialize, Serialize};

/// One bounded daily status per market. Visitors join the local inspection queue
/// only after a paid journey actually arrives from a town under a health notice.
#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CivicHealth {
    pub(crate) last_day: Option<i64>,
    pressure: u8,
    under_notice: bool,
    arriving: u32,
}

impl CivicHealth {
    pub(crate) fn empty(&self) -> bool { *self == Self::default() }
    pub(crate) fn valid(&self, day: i64) -> bool {
        self.pressure <= 12 && self.last_day.is_none_or(|d| (0..=day).contains(&d))
            && (!self.under_notice || self.pressure >= 3 && self.last_day.is_some())
    }
    pub(crate) fn under_notice(&self) -> bool { self.under_notice }
    pub(crate) fn receive(&mut self, group: u32) { self.arriving = self.arriving.saturating_add(group); }
    pub(crate) fn requests(&self, urban: u64) -> [i64; 4] {
        if urban == 0 { return [0; 4]; }
        // The appropriation is per four-week service review. Lots are catalogue
        // milli-units, never cash equivalents or an assumed supply of drugs.
        let base = urban.div_ceil(1000).min(1_000_000) as i64;
        let care = base * (1 + i64::from(self.pressure)) + i64::from(self.arriving).min(urban as i64);
        let days = crate::formal_bootstrap::ai::REVIEW_DAYS;
        [care * days, care * days, base * days, base * days]
    }
    pub(crate) fn advance(&mut self, day: i64, urban: u64, concentrated: bool,
        deprivation: bool, food_gap: bool, contested: bool, water_gap: bool,
        works: u64, care: u64) -> bool
    {
        if self.last_day.is_some_and(|d| d >= day) { return false; }
        let arrivals = std::mem::take(&mut self.arriving);
        let queue_overflow = u64::from(arrivals) > care;
        let burden = urban > 0 && ((concentrated && deprivation && (food_gap || water_gap || contested))
            || (queue_overflow && (food_gap || water_gap || contested)));
        let prior = self.under_notice;
        if burden {
            self.pressure = self.pressure.saturating_add(2).min(12);
            // Only already-delivered supplies can relieve this day's case load.
            let need = urban.div_ceil(1000).saturating_add(u64::from(arrivals));
            if care >= need { self.pressure = self.pressure.saturating_sub(2); }
            if works >= urban.div_ceil(1000) { self.pressure = self.pressure.saturating_sub(1); }
        } else {
            self.pressure = self.pressure.saturating_sub(1 + u8::from(care > 0));
        }
        self.under_notice = self.pressure >= if prior { 3 } else { 6 };
        self.last_day = Some(day);
        self.under_notice && !prior
    }

    /// Extra generic all-cause mortality during an unresolved local health emergency.
    pub(crate) fn monthly_excess(&self) -> f64 {
        if self.under_notice { f64::from(self.pressure) / 10_000. } else { 0. }
    }
}
