//! V32 Clichy residential lighting sample. Hachette 1900, p. 102,
//! describes apartments lit up to 23:00 or earlier. The annual example
//! is neither demand nor an entitlement. Only the metered bid sets kWh.
use super::{ARC_W, HOURS, KWH, MAX_KWH, evening_window};
use crate::formal_macro::paris_lighting::twilight;

const NAMEPLATE_W: u64 = 80_000;
const CUTOFF: u32 = 23 * 60;
const WATCH_START: u32 = 1440 - HOURS as u32 * 60;

// Rebuild from the candidate and the actual settlement day. No volatile
// quote, current weather or subsequent plant expansion is a replay input.
pub(in super::super) fn home_limit(day: i64, lighting: bool) -> u64 {
    if lighting { Evening::closing(day).map_or(0, Evening::home_limit) } else { u64::MAX }
}

pub(in super::super) fn shift_peak(day: i64, homes: u64, avenue: bool, lighting: bool, square: bool) -> Option<u64> {
    if homes == 0 { return None; }
    if square {
        if !lighting { return None; }
        let domestic = Evening::closing(day)?.peak_w(homes, false)?;
        let (public, peak) = crate::formal_macro::paris_lighting::batignolles::public_load(day, domestic, avenue, true)?;
        return (homes + public <= MAX_KWH && peak <= NAMEPLATE_W).then_some(peak);
    }
    if lighting {
        Evening::closing(day)?.peak_w(homes, avenue)
    } else {
        super::fits(day, homes, avenue).then(|| homes * 1000 / HOURS + u64::from(avenue) * ARC_W)
    }
}

pub(super) fn window_note(day: i64) -> Option<String> {
    let hours = Evening::closing(day)?;
    Some(format!("住宅照明样本 · {:02}:{:02}–23:00 · 可照 {} 分钟 · 单机最多 {} 千瓦时",
        hours.start / 60, hours.start % 60, hours.minutes(), hours.home_limit()))
}

#[derive(Clone, Copy)]
pub(super) struct Evening {
    pub(super) start: u32,
    avenue_open: bool,
}

impl Evening {
    pub(super) fn closing(day: i64) -> Option<Self> {
        if day <= 0 { return None; }
        // The closing minute is midnight. Both circuits refer to the
        // immediately preceding local evening, including on 1 January.
        Some(Self {
            start: twilight(day - 1, true).max(WATCH_START),
            avenue_open: evening_window(day, HOURS as i64),
        })
    }

    fn minutes(self) -> u64 { u64::from(CUTOFF.saturating_sub(self.start)) }

    // Whole kWh offered to the household auction. Do not reserve any
    // capacity for an avenue job ahead of the residential bidder.
    pub(super) fn home_limit(self) -> u64 {
        MAX_KWH.min(NAMEPLATE_W * self.minutes() / 60_000)
    }

    // Both circuits keep the full watch's payroll and fuel rules. The
    // 23:10–24:00 street block follows the domestic cutoff. Meter the
    // sum of energies but the larger instantaneous load. A zero home
    // window cannot, by itself, authorize a municipal generation order.
    pub(super) fn peak_w(self, homes: u64, avenue: bool) -> Option<u64> {
        if homes > self.home_limit() || avenue && (!self.avenue_open || homes + KWH > MAX_KWH) {
            return None;
        }
        let domestic = if homes == 0 { 0 } else {
            (homes * 60_000).div_ceil(self.minutes())
        };
        let peak = domestic.max(if avenue { ARC_W } else { 0 });
        (peak <= NAMEPLATE_W).then_some(peak)
    }
}
