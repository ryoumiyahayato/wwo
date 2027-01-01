//! The watch is an attribution of the completed shift. Never reconstruct
//! its coal purchases or payroll from a saved light count or a quotation.
use super::{lighting::Evening, ShiftMeter, ARC_W, HOURS, LOT};
use crate::formal_macro::{local::GeneratorDispatch, paris_lighting::batignolles};
use crate::formal_save::invalid;
use serde::Serialize;
use std::io;
use super::bridges::{Distribution, SectionLoad};

#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Intervals {
    Uniform(Vec<Interval>),
    Sections(Vec<SectionLoad>),
}

#[derive(Clone, Serialize)]
struct Interval {
    start: u32,
    end: u32,
    home_wh: u64,
    avenue_wh: u64,
    square_wh: u64,
    peak_w: u64,
}

#[derive(Clone, Serialize)]
pub(crate) struct Watch {
    intervals: Intervals,
    staffed_hours: u64,
    generated_wh: u64,
    coal_prepaid_kg: i64,
    coal_shelf_kg: i64,
    coal_direct_kg: i64,
    coal_replacement_centimes: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_cement: Option<Cement>,
    materials_netted_centimes: i64,
    materials_advanced_centimes: i64,
    wages_accrued_centimes: f64,
    wages_advanced_centimes: i64,
    home_wholesale_centimes: i64,
    street_wholesale_centimes: i64,
    square_wholesale_centimes: i64,
}

#[derive(Clone, Serialize)]
struct Cement {
    prepaid_kg: i64,
    shelf_kg: i64,
    replacement_centimes: f64,
}

impl crate::formal_macro::LocalMarket {
    // A live completed watch can explain the margin of this shift only.
    // The rounded wholesale invoice is not another sale, and it can be
    // outstanding. Never value the next shift or a new bay from this rate.
    pub(crate) fn clichy_watch_margin(&self, day: i64, account: &str, lots: i64) -> Option<f64> {
        let meter = self.power.as_deref().filter(|p| p.settled && p.day == day)?;
        let circuits = meter.circuits.as_deref()?;
        let station = circuits.generator_dispatch.get(super::FIRM)?;
        let contract = circuits.contract.as_deref()?;
        let receipt = contract.receipt.as_deref()?;
        let watch = receipt.watch.as_deref()?;
        let r = receipt.dispatch.as_deref()?;
        if station.account != account || lots <= 0 || r.day != day || r.lots != lots
            || r.home_sent_kwh == 0 || r.purchased_kwh.iter().sum::<u64>() != r.home_sent_kwh
            || station.wholesale_invoice_centimes != r.wholesale_invoice_centimes {
            return None;
        }
        // Match the station's unit and rounding order. The treasury paid
        // maintenance to the workers, so only energy enters this invoice.
        let public = watch.street_wholesale_centimes + watch.square_wholesale_centimes;
        let sold = if public == 0 {
            (r.signed_kwh.iter().sum::<u64>() as f64 / 1000. * 1000. / LOT as f64).min(lots as f64)
        } else { r.home_sent_kwh as f64 / LOT as f64 };
        let domestic = contract.wholesale_centimes_per_mwh * LOT as f64 / 1000. * sold;
        let sale = domestic + public as f64;
        if sale.round() as i64 != r.wholesale_invoice_centimes { return None; }
        let cement = watch.added_cement.as_ref().map_or(0., |c| c.replacement_centimes);
        Some(sale - watch.coal_replacement_centimes - cement - watch.wages_accrued_centimes)
    }
}

impl Watch {
    fn previous_intervals(r: &ShiftMeter) -> io::Result<(Intervals, u64)> {
        let start = Evening::closing(r.day).ok_or_else(|| invalid("missing Clichy evening"))?.start;
        let minutes = u64::from(1380_u32.saturating_sub(start));
        if minutes == 0 || r.home_sent_kwh == 0
            || r.purchased_kwh.iter().sum::<u64>() != r.home_sent_kwh
            || r.generated_kwh.div_ceil(LOT) != r.lots as u64 {
            return Err(invalid("unsettled Clichy residential delivery"));
        }
        // Split only at actual changes of load. Floor cumulative Wh at each
        // boundary so the remainder stays on the original circuit.
        let mut times = vec![1440 - HOURS as u32 * 60, start, 1380, 1440];
        if r.square.is_some() { times.push(1320); }
        if r.avenue_kwh > 0 { times.push(1390); }
        times.sort_unstable();
        times.dedup();
        let home = |at: u32| r.home_sent_kwh * 1000 * u64::from(at.min(1380).saturating_sub(start)) / minutes;
        let square = |at: u32| if r.square.is_some() {
            batignolles::POWER_W * u64::from(at.saturating_sub(1320)) / 60
        } else { 0 };
        let mut intervals = Vec::new();
        let mut generated_wh = 0;
        let mut peak = 0;
        for pair in times.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let home_wh = home(b) - home(a);
            let square_wh = square(b) - square(a);
            let avenue_wh = if a == 1390 { r.avenue_kwh * 1000 } else { 0 };
            let peak_w = u64::from(a >= start && a < 1380) * (r.home_sent_kwh * 60_000).div_ceil(minutes)
                + u64::from(square_wh > 0) * batignolles::POWER_W + u64::from(avenue_wh > 0) * ARC_W;
            peak = peak.max(peak_w);
            generated_wh += home_wh + square_wh + avenue_wh;
            intervals.push(Interval { start: a, end: b, home_wh, avenue_wh, square_wh, peak_w });
        }
        if generated_wh != r.generated_kwh * 1000 || peak != r.peak_w {
            return Err(invalid("unbalanced Clichy watch"));
        }
        Ok((Intervals::Uniform(intervals), generated_wh))
    }

    pub(super) fn settle(r: &ShiftMeter, station: &GeneratorDispatch, entry: bool) -> io::Result<Self> {
        let (intervals, generated_wh) = if entry {
            let delivery = Distribution::settled(r, station)
                .ok_or_else(|| invalid("unbalanced Clichy feeder delivery"))?;
            (Intervals::Sections(delivery.intervals), delivery.sent_kwh * 1000)
        } else {
            Self::previous_intervals(r)?
        };
        let coal = station.materials.get("coal").ok_or_else(|| invalid("missing Clichy coal"))?;
        let charged = r.lots * 50;
        let added_cement = if let Some(original) = r.original_batches {
            let kg = r.lots - original;
            let supply = station.materials.get("cement")
                .filter(|m| (0..=kg).contains(&m.spot_withdrawn_milli) && m.direct_milli == 0)
                .ok_or_else(|| invalid("missing Clichy added bay materials"))?;
            Some(Cement {
                prepaid_kg: kg - supply.spot_withdrawn_milli,
                shelf_kg: supply.spot_withdrawn_milli,
                replacement_centimes: kg as f64 * supply.replacement_centimes_per_unit / 1000.,
            })
        } else { None };
        let municipal = r.square.as_ref().map_or(0, |s| s.paid_centimes);
        let domestic = station.wholesale_invoice_centimes - r.avenue_paid_centimes - municipal;
        if domestic < 0
            || !(0..=charged).contains(&coal.spot_withdrawn_milli)
            || !(0..=coal.spot_withdrawn_milli).contains(&coal.direct_milli) {
            return Err(invalid("unbalanced Clichy watch"));
        }
        Ok(Self {
            intervals, staffed_hours: HOURS * 9 * (1 + r.lots - r.original_batches.unwrap_or(r.lots)) as u64, generated_wh,
            coal_prepaid_kg: charged - coal.spot_withdrawn_milli,
            coal_shelf_kg: coal.spot_withdrawn_milli - coal.direct_milli,
            coal_direct_kg: coal.direct_milli,
            coal_replacement_centimes: charged as f64 * coal.replacement_centimes_per_unit / 1000.,
            added_cement,
            materials_netted_centimes: station.netted_material_centimes,
            materials_advanced_centimes: station.advanced_material_centimes,
            wages_accrued_centimes: station.actual_payroll_centimes.ok_or_else(|| invalid("missing Clichy payroll"))?,
            wages_advanced_centimes: station.advanced_payroll_centimes,
            home_wholesale_centimes: domestic,
            street_wholesale_centimes: r.avenue_paid_centimes,
            square_wholesale_centimes: municipal,
        })
    }
}
