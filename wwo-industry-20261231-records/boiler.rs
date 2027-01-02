//! Physical requirements for the single original Clichy unit. No purchase,
//! payroll, production, battery discharge or invoice follows from an estimate.
use crate::formal_macro::paris_lighting::arcs::KWH;

const SHIFT_MINUTES: u64 = 8 * 60;
const ARC_MINUTES: u64 = 50;
const UNIT_W: u64 = 80_000;
const SHIFT_WH: u64 = 10 * 60_000;

pub(crate) struct Duty {
    /// Paris minutes from midnight. Only a contiguous live run within the
    /// paid shift can cover the street circuit. No storage is represented.
    pub shift_start: u16,
    pub run_start: u16,
    pub run_end: u16,
    pub avenue_start: Option<u16>,
    pub household_kwh: u64,
    pub effective_capacity_wh: u64,
}

/// These are required operating inputs, not free allowances for missing data.
pub(crate) struct Conditions {
    pub wire_loss_bp: u16,
    pub belt_loss_bp: u16,
    pub minimum_running_w: u64,
    pub start_and_standby_coal_kg: u64,
    pub additional_feed_litres: u64,
}

pub(crate) struct Requirements {
    pub minutes: u64,
    pub paid_hours_by_trade: [u64; 3],
    pub home_wh: u64,
    pub avenue_wh: u64,
    pub network_loss_wh: u64,
    pub generated_wh: u64,
    pub peak_w: u64,
    pub steam_g: u64,
    pub feed_litres: u64,
    pub running_coal_kg: u64,
    pub total_coal_kg: u64,
}

/// Willebroeck De Naeyer trial, Watrin, Le Constructeur (1878), p. 63.
/// Raw coal only. Neither temperature establishes the Paris intake temperature.
pub(crate) enum Feed { ZeroC, ThirtySixC }

impl Duty {
    /// Uniform residential load during the specified run, with the entire
    /// street load superimposed for its actual 50 minutes. A shorter run
    /// never reduces the existing six + two + one posts or their eight hours.
    pub(crate) fn requirements(&self, c: &Conditions, feed: Feed,
        grams_per_brake_cv_hour: u64) -> Option<Requirements> {
        let minutes = u64::from(self.run_end.checked_sub(self.run_start)?);
        let shift_end = u64::from(self.shift_start) + SHIFT_MINUTES;
        if self.shift_start < 12 * 60 || shift_end > 24 * 60
            || self.run_start < self.shift_start || u64::from(self.run_end) > shift_end
            || minutes == 0 || self.household_kwh == 0 || self.household_kwh > SHIFT_WH / 1000
            || !(1..10_000).contains(&c.wire_loss_bp) || !(1..10_000).contains(&c.belt_loss_bp)
            || c.start_and_standby_coal_kg == 0 || c.minimum_running_w == 0
            || grams_per_brake_cv_hour == 0 { return None; }
        let avenue_wh = if let Some(start) = self.avenue_start {
            if start < self.run_start || u64::from(start) + ARC_MINUTES > u64::from(self.run_end) {
                return None;
            }
            KWH * 1000
        } else { 0 };
        let home_wh = self.household_kwh * 1000;
        let net_wh = home_wh + avenue_wh;
        let wire = 10_000 - u64::from(c.wire_loss_bp);
        let generated_wh = (net_wh * 10_000).div_ceil(wire);
        if generated_wh > SHIFT_WH.min(self.effective_capacity_wh) { return None; }
        let arc_w = avenue_wh * 60 / ARC_MINUTES;
        let peak_numerator = (home_wh * 60 + arc_w * minutes) * 10_000;
        let peak_w = peak_numerator.div_ceil(minutes * wire);
        let base_w = if minutes == ARC_MINUTES && avenue_wh > 0 {
            peak_numerator / (minutes * wire)
        } else { home_wh * 60 * 10_000 / (minutes * wire) };
        if peak_w > UNIT_W || base_w < c.minimum_running_w { return None; }

        // Maréchal pp. 222–225. Use 92% industrial dynamo efficiency as
        // a comparison, not a measured curve for the 1900 machine.
        // 1 metric hp = 735.5 W. Keep the steam rate an explicit scenario
        // input: a maker's guarantee is not a minimum at partial load.
        let steam = |wh: u64| wh.checked_mul(grams_per_brake_cv_hour)?
            .checked_mul(2_000_000)
            .map(|n| n.div_ceil(1471 * 92 * (10_000 - u64::from(c.belt_loss_bp))));
        if steam(peak_w)? > 2_500_000 { return None; }
        let steam_g = steam(generated_wh)?;
        let feed_litres = steam_g.div_ceil(1000).checked_add(c.additional_feed_litres)?;
        let evaporation = match feed { Feed::ZeroC => 8230, Feed::ThirtySixC => 8550 };
        // Whole kg are purchased once, after conversion. Do not round the
        // vapour up to whole litres a second time for the firing calculation.
        let running_coal_kg = steam_g.div_ceil(evaporation);
        let total_coal_kg = running_coal_kg.checked_add(c.start_and_standby_coal_kg)?
            .max(50).max((generated_wh * 50).div_ceil(60_000));
        Some(Requirements {
            minutes, paid_hours_by_trade: [48, 16, 8], home_wh, avenue_wh,
            network_loss_wh: generated_wh - net_wh, generated_wh, peak_w,
            steam_g, feed_litres, running_coal_kg, total_coal_kg,
        })
    }
}
