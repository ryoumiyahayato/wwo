//! Clichy five-wire distribution, Maréchal pp. 217–219. Two outside
//! conductors span four 110 V sections. Neither the station serving the
//! square nor its actual neutral currents or storage mode are identified.
use super::{HOURS, KWH, LOT, MAX_KWH, ShiftMeter, lighting::Evening};
use crate::formal_household::demand::allocate_stock;
use crate::formal_macro::{local::GeneratorDispatch, paris_lighting::{arcs, batignolles}};
use serde::Serialize;

const SECTIONS: u64 = 4;
const STEP_V: u64 = 110;
const LINE_V: u64 = SECTIONS * STEP_V;
const ARC_A: u64 = 10;
const ENTRY_W: u64 = 80_000;
const HOME_END: u32 = 23 * 60;
const STREET_START: u32 = 1440 - 50;
const SQUARE_START: u32 = 1440 - batignolles::MINUTES as u32;

#[derive(Clone, Serialize)]
pub(super) struct SectionLoad {
    start: u32,
    end: u32,
    home_wh: u64,
    avenue_wh: u64,
    square_wh: u64,
    outside_strings: u64,
    single_section_strings: u64,
    amps_per_active_string: u64,
    min_busiest_section_ma: u64,
    peak_w: u64,
    spare_entry_w: u64,
}

#[derive(Clone, Serialize)]
pub(super) struct Distribution {
    pub(super) intervals: Vec<SectionLoad>,
    peak_w: u64,
    pub(super) sent_kwh: u64,
}

impl Distribution {
    // Apply the existing original-bay limit to municipal blocks. Extra
    // residential crews do not create a second connection or a larger entry.
    pub(super) fn plan(day: i64, homes: u64, avenue: bool, square: bool,
        staffed_lots: i64, original_lots: i64) -> Option<Self> {
        let start = Evening::closing(day)?.start;
        let minutes = u64::from(HOME_END.checked_sub(start)?);
        if minutes == 0 || homes == 0 || homes > MAX_KWH || staffed_lots <= 0
            || !(1..=10).contains(&original_lots)
            || avenue && !arcs::evening_window(day, HOURS as i64)
            || square && !batignolles::dark_request(day) { return None; }
        let sent_kwh = homes + u64::from(avenue) * KWH + u64::from(square) * batignolles::KWH;
        let lots = sent_kwh.div_ceil(LOT) as i64;
        if sent_kwh > MAX_KWH || lots > staffed_lots || (avenue || square) && lots > original_lots {
            return None;
        }
        let mut cuts = vec![1440 - HOURS as u32 * 60, start, HOME_END, 1440];
        if avenue { cuts.push(STREET_START); }
        if square { cuts.push(SQUARE_START); }
        cuts.sort_unstable();
        cuts.dedup();
        let home = |t: u32| homes * 1000 * u64::from(t.min(HOME_END).saturating_sub(start)) / minutes;
        let mut intervals = Vec::new();
        let mut peak_w = 0;
        let mut delivered = [0; 3];
        for span in cuts.windows(2) {
            let (a, b) = (span[0], span[1]);
            let street = u64::from(avenue && a >= STREET_START) * (arcs::LAMPS / 8);
            let pairs = u64::from(square && a >= SQUARE_START) * (batignolles::LAMPS / 2);
            let street_w = street * LINE_V * ARC_A;
            let park_w = pairs * STEP_V * ARC_A;
            // Never infer peak watts from the rounded interval Wh.
            let numerator = (street_w + park_w) * minutes
                + u64::from(a >= start && a < HOME_END) * homes * 60_000;
            let watts = numerator.div_ceil(minutes);
            let spare_entry_w = ENTRY_W.checked_sub(watts)?;
            peak_w = peak_w.max(watts);
            // A full-width string draws once across all sections. Five
            // modeled 110 V pairs need at least two on one section. Their
            // location and the split of the household load remain unknown.
            let min_busiest_section_ma = (numerator * 1000).div_ceil(minutes * LINE_V)
                .max((street + pairs.div_ceil(SECTIONS)) * ARC_A * 1000);
            let energy = |w: u64, from: u32| {
                let at = |t: u32| w * u64::from(t.saturating_sub(from)) / 60;
                at(b) - at(a)
            };
            let home_wh = home(b) - home(a);
            let avenue_wh = energy(street_w, STREET_START);
            let square_wh = energy(park_w, SQUARE_START);
            delivered[0] += home_wh;
            delivered[1] += avenue_wh;
            delivered[2] += square_wh;
            intervals.push(SectionLoad {
                start: a, end: b, home_wh, avenue_wh, square_wh,
                outside_strings: street, single_section_strings: pairs,
                amps_per_active_string: u64::from(street + pairs > 0) * ARC_A,
                min_busiest_section_ma, peak_w: watts, spare_entry_w,
            });
        }
        (delivered == [homes * 1000, u64::from(avenue) * KWH * 1000,
            u64::from(square) * batignolles::KWH * 1000])
            .then_some(Self { intervals, peak_w, sent_kwh })
    }

    // Use actual paid light tickets and household delivery. A partial
    // domestic shift cannot release an unsigned remainder to either light.
    // This runs alongside the existing ticket, meter and ledger validation.
    pub(super) fn delivered(r: &ShiftMeter) -> Option<Self> {
        let avenue = r.avenue_kwh > 0;
        let square = r.square.is_some();
        if !(1..=10).contains(&r.lots) || r.generated_kwh > MAX_KWH
            || r.generated_kwh.div_ceil(LOT) != r.lots as u64
            || r.original_batches.is_some_and(|n| n <= 0 || n >= r.lots)
            || r.signed_kwh.iter().any(|&q| q > MAX_KWH)
            || !matches!((r.avenue_kwh, r.avenue_paid_centimes, r.maintenance_centimes),
                (0, 0, 0) | (KWH, 1.., 1..))
            || r.square.as_ref().is_some_and(|s| s.kwh != batignolles::KWH
                || s.paid_centimes <= 0 || s.maintenance_centimes <= 0) { return None; }
        let signed = r.signed_kwh.iter().sum::<u64>();
        if signed > Evening::closing(r.day)?.home_limit()
            || r.home_sent_kwh != signed.min(r.lots as u64 * LOT)
            || (avenue || square) && r.home_sent_kwh != signed
            || r.purchased_kwh != allocate_stock(r.home_sent_kwh, r.signed_kwh) {
            return None;
        }
        let plan = Self::plan(r.day, r.home_sent_kwh, avenue, square, r.lots,
            r.original_batches.unwrap_or(r.lots))?;
        (plan.sent_kwh == r.generated_kwh && plan.peak_w == r.peak_w).then_some(plan)
    }

    // Live only. Accrual on the completed roster does not imply a second
    // cash transfer or that every fractional wage was paid in full today.
    pub(super) fn settled(r: &ShiftMeter, station: &GeneratorDispatch) -> Option<Self> {
        let wage = station.actual_payroll_centimes?;
        let public = r.avenue_paid_centimes.checked_add(r.square.as_ref().map_or(0, |s| s.paid_centimes))?;
        if !wage.is_finite() || wage <= 0. || station.wholesale_invoice_centimes < public
            || r.wholesale_invoice_centimes != station.wholesale_invoice_centimes { return None; }
        Self::delivered(r)
    }
}
