//! The closed direct-current shift is a receipt, never an entitlement.
use super::*;
pub(super) mod lighting;
mod bridges;
mod watch;
pub(crate) use watch::Watch;
use crate::formal_macro::paris_lighting::{arcs::{evening_window, KWH}, carbon::Job};

const FIRM: &str = "firm:paris_clichy_1890";
const HOURS: u64 = 8;
const LOT: u64 = 60;
const MAX_KWH: u64 = 600;
const ARC_W: u64 = KWH * 60_000 / 50;

pub(super) fn entry_fits(day: i64, homes: u64, avenue: bool, square: bool,
    staffed: i64, retained: i64) -> bool {
    bridges::Distribution::plan(day, homes, avenue, square, staffed, retained).is_some()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SquareReading {
    kwh: u64,
    paid_centimes: i64,
    maintenance_centimes: i64,
}

// One paid 16:00–24:00 watch. Model a uniform domestic load. The final
// 50 minutes are inside the preceding evening, never tomorrow's battery.
pub(super) fn fits(day: i64, homes: u64, avenue: bool) -> bool {
    homes > 0 && homes <= MAX_KWH
        && (!avenue || evening_window(day, HOURS as i64) && homes + KWH <= MAX_KWH
            && homes * 1000 / HOURS + ARC_W <= 80_000)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShiftMeter {
    day: i64,
    lots: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_batches: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refit_lot_kwh: Option<u64>,
    generated_kwh: u64,
    home_sent_kwh: u64,
    signed_kwh: [u64; 5],
    purchased_kwh: [u64; 5],
    retail_ticks_per_mwh: u64,
    opening_ticks: [u32; 5],
    retail_paid_centimes: [u64; 5],
    avenue_kwh: u64,
    avenue_paid_centimes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    square: Option<SquareReading>,
    maintenance_centimes: i64,
    wholesale_invoice_centimes: i64,
    peak_w: u64,
    // The catalogue has no measured line loss. The accounted output
    // covers the two feeders only. Unknown losses are not battery losses.
    wire_loss_wh: Option<u64>,
}

impl LocalMarket {
    pub(crate) fn clichy_statement(&self, day: i64, lots: i64) -> Vec<String> {
        let offer = self.power.as_ref().filter(|p| p.settled && p.day == day).and_then(|p| {
            let line = p.circuits.as_ref()?.contract.as_ref()?;
            Some(line.reserve.as_ref()?.notes(p.connected_mwh, line))
        });
        if let Some(r) = self.last_clichy.as_deref().filter(|r| r.day == day && r.lots == lots) {
            let mut notes = self.clichy_notes(day, true);
            if r.refit_lot_kwh.is_some() { return notes; }
            if let Some(rows) = offer { notes.extend(rows); }
            let bought = r.purchased_kwh.iter().sum::<u64>();
            notes.push(format!("公灯实交 {} 千瓦时 · 住宅入线未购 {} 千瓦时 · 维护费另付",
                r.avenue_kwh + r.square.as_ref().map_or(0, |s| s.kwh), r.home_sent_kwh - bought));
            return notes;
        }
        if lots <= 0 { return offer.map(Vec::from).unwrap_or_default(); }
        // A replacement's full batch output is not its delivery. Use only
        // the completed live reading, never a later recipe or the city total.
        let reading = || {
            let meter = self.power.as_ref().filter(|p| p.settled && p.day == day)?;
            let gross = *meter.generation_milli_mwh.get(FIRM)?;
            let c = meter.circuits.as_deref()?;
            let spill = c.replacement_spill_kwh?;
            let peak = c.replacement_entry_peak_w?;
            let sent = c.residential_supply_milli_mwh;
            let bought = c.residential_purchase_milli_mwh_by_class.iter().sum::<u64>();
            let unbought = u64::try_from(sent).ok()?.checked_sub(bought)?;
            if spill < 0 || sent.checked_add(spill)? != gross || c.municipal_kwh() != 0 { return None; }
            let invoice = c.generator_dispatch.get(FIRM)?.wholesale_invoice_centimes;
            Some(vec![
                format!("第 {day} 日 · 改装机 {lots} 批 · 总发电量 {gross} 千瓦时 · 厂端弃电 {spill} 千瓦时"),
                format!("住宅入线 {sent} 千瓦时 · 实购 {bought} 千瓦时 · 入线未购 {unbought} 千瓦时"),
                format!("入线峰值 {:.3} 千瓦 · 线损未知 · 未接公灯", peak as f64 / 1000.),
                format!("电厂批发票 {invoice} 生丁 · 收现与应收见生产账"),
            ])
        };
        reading().unwrap_or_else(|| vec![format!(
            "第 {day} 日 · 实产 {lots} 批 · 缺当班分路读数，总发电量、入线与弃电未知。")])
    }

    pub(crate) fn clichy_notes(&self, day: i64, lighting: bool) -> Vec<String> {
        let Some(r) = self.last_clichy.as_deref().filter(|r| r.day == day) else { return Vec::new() };
        let bought = r.purchased_kwh.iter().sum::<u64>();
        let paid = r.retail_paid_centimes.iter().sum::<u64>();
        if r.refit_lot_kwh.is_some() {
            let signed = r.signed_kwh.iter().sum::<u64>();
            return vec![
                format!("第 {day} 日 · 改装机 {} 批 · 总发电量 {} 千瓦时 · 厂端弃电 {} 千瓦时",
                    r.lots, r.generated_kwh, r.generated_kwh - r.home_sent_kwh),
                format!("住宅签约 {signed} 千瓦时 · 入线 {} 千瓦时 · 实购 {bought} 千瓦时 · 签后未交 {} 千瓦时",
                    r.home_sent_kwh, signed - bought),
                format!("入线峰值 {:.3} 千瓦 · 线损未知 · 未接公灯", r.peak_w as f64 / 1000.),
                format!("住宅实付 {paid} 生丁 · 电厂批发票 {} 生丁 · 收现与应收见生产账", r.wholesale_invoice_centimes),
            ];
        }
        let added = r.lots - r.original_batches.unwrap_or(r.lots);
        let mut notes = vec![
            format!("第 {day} 日 · 16–24 时 · {} 岗 {} 工时 · 煤 {} 千克", (1 + added) * 9, (1 + added) * 72, r.lots * 50),
            format!("直送发电 {} 千瓦时 · 模型峰值 {:.3} 千瓦 · 线损未知", r.generated_kwh, r.peak_w as f64 / 1000.),
            format!("住宅送出 {} 千瓦时 · 实购 {bought} 千瓦时 · 实付 {paid} 生丁", r.home_sent_kwh),
            format!("电厂批发票 {} 生丁 · 含市政电费，收现见生产账", r.wholesale_invoice_centimes),
        ];
        if let Some(original) = r.original_batches {
            notes.push(format!("原机 {original} 批 · 新增机 {added} 批 · 新增机水泥 {added} 千克"));
        }
        if lighting {
            notes.extend(lighting::window_note(day));
        }
        if r.avenue_kwh > 0 {
            notes.push(format!("街灯 50 分钟 · 灯弧 9 度 · 调节损耗 2 度 · 电费 {} 生丁 · 维护 {} 生丁",
                r.avenue_paid_centimes, r.maintenance_centimes));
        }
        if let Some(s) = &r.square {
            notes.push(format!("巴蒂尼奥勒广场 · 模型 22–24 时 · 灯弧 9 度 · 调节损耗 2 度 · 电费 {} 生丁 · 维护 {} 生丁",
                s.paid_centimes, s.maintenance_centimes));
        }
        notes
    }

    pub(crate) fn clichy_generation(&self, day: i64, lots: i64) -> Option<i64> {
        let r = self.last_clichy.as_deref()?;
        (r.day == day && r.lots == lots).then_some(r.generated_kwh as i64)
    }

    pub(crate) fn has_clichy_shift(&self) -> bool {
        self.last_clichy.as_ref().is_some_and(|r| r.refit_lot_kwh.is_none())
    }

    pub(crate) fn clichy_refit_lot(&self) -> Option<u64> {
        self.last_clichy.as_ref()?.refit_lot_kwh
    }

    pub(crate) fn clichy_original_batches(&self) -> Option<i64> {
        self.last_clichy.as_deref()?.original_batches
    }

    pub(crate) fn valid_clichy_shift(&self, day: i64, ledger: &Ledger, market: &str, lighting: bool,
        batignolles: bool, entry: bool) -> bool {
        let Some(r) = self.last_clichy.as_deref() else { return false };
        if r.square.as_ref().is_some_and(|s| !batignolles || s.kwh != KWH) { return false; }
        let public = r.avenue_kwh.saturating_add(r.square.as_ref().map_or(0, |s| s.kwh));
        let replacement = r.refit_lot_kwh.is_some();
        if r.day != day || day <= 0 || r.lots <= 0
            || r.original_batches.is_some_and(|n| n < 1 || n >= r.lots || public != 0)
            || r.wire_loss_wh.is_some()
            || !replacement && (r.lots > 10 || r.generated_kwh > MAX_KWH
                || r.generated_kwh.div_ceil(LOT) != r.lots as u64)
            || r.signed_kwh.iter().any(|&q| q > MAX_KWH)
            || r.retail_ticks_per_mwh > i32::MAX as u64 * PRICE_SCALE as u64
            || r.retail_ticks_per_mwh == 0 && (!replacement || r.signed_kwh != [0; 5])
            || !matches!(r.avenue_kwh, 0 | KWH)
            || !entry && lighting::shift_peak(day, r.home_sent_kwh, r.avenue_kwh > 0, lighting, r.square.is_some()) != Some(r.peak_w)
            || !replacement && r.home_sent_kwh.checked_add(public) != Some(r.generated_kwh) {
            return false;
        }
        let signed = r.signed_kwh.iter().sum::<u64>();
        if let Some(lot) = r.refit_lot_kwh {
            if !entry || !lighting || public != 0 || r.original_batches.is_some() || lot == 0
                || lot.checked_mul(r.lots as u64) != Some(r.generated_kwh)
                || signed > lighting::home_limit(day, true)
                || r.home_sent_kwh != signed.min(r.generated_kwh)
                || r.purchased_kwh != demand::allocate_stock(r.home_sent_kwh, r.signed_kwh)
                || r.peak_w != lighting::shift_peak(day, r.home_sent_kwh, false, true, false).unwrap_or(0) {
                return false;
            }
        } else if entry {
            if bridges::Distribution::delivered(r).is_none() { return false; }
        } else if signed > MAX_KWH || signed > lighting::home_limit(day, lighting)
            || r.home_sent_kwh != signed.min(r.lots as u64 * LOT)
            || public > 0 && signed != r.home_sent_kwh
            || r.purchased_kwh != demand::allocate_stock(r.home_sent_kwh, r.signed_kwh) { return false; }
        let Some(balance) = self.clichy_meter_prepayment else { return false };
        // A wholly curtailed replacement with no subscriptions has no
        // electricity row in the basket. It cannot debit any household.
        let Some(checkout) = self.class_checkout.as_ref() else { return false };
        let classes = checkout.get(POWER);
        if classes.is_none() && (!replacement || signed > 0) { return false; }
        let scale = u128::from(demand::METER_TICKS_PER_CENTIME);
        for i in 0..5 {
            let q = r.purchased_kwh[i];
            if r.retail_paid_centimes[i] > 0 {
                let center = crate::formal_macro::paris_lighting::CENTER;
                let minute = day * 1440;
                let id = format!("household-retail:{center}:{minute}:{i}");
                let Ok(account) = ledger.opening_class_account(center, i) else { return false };
                let seller = Ledger::market_account_id(market);
                // The basket is the actual single debit. The electric share
                // must fit it, never post a second household transaction.
                if ledger.payment_minute(&id) != Some(minute)
                    || ledger.posted_amount(&id, &account, &seller, "purchase", center)
                        .is_none_or(|paid| paid < 0 || (paid as u64) < r.retail_paid_centimes[i]) {
                    return false;
                }
            }
            if q > r.signed_kwh[i] || classes.is_some_and(|c| (c.amounts[i][1] * 1000. - q as f64).abs() > 1e-6
                || replacement && (c.amounts[i][0] * 1000. - r.signed_kwh[i] as f64).abs() > 1e-6)
                || u128::from(r.opening_ticks[i]) >= scale
                || u128::from(r.opening_ticks[i]) + u128::from(r.retail_paid_centimes[i]) * scale
                    != u128::from(q) * u128::from(r.retail_ticks_per_mwh) + u128::from(balance[i]) {
                return false;
            }
        }
        let payment = self.avenue_carbons.as_deref().and_then(|book|
            book.lot.iter().chain(&book.prior).find(|p| p.day == day && p.job == Job::Light));
        if let Some(p) = payment {
            if r.avenue_kwh != KWH || r.avenue_paid_centimes != p.power || r.maintenance_centimes != p.wage
                || p.power <= 0 || p.power as u64 > demand::precise_expense(KWH, r.retail_ticks_per_mwh) {
                return false;
            }
        } else if r.avenue_kwh != 0 || r.avenue_paid_centimes != 0 || r.maintenance_centimes != 0 {
            return false;
        }
        let square = self.avenue_carbons.as_deref().and_then(|b| b.square.as_deref()).and_then(|book|
            book.lot.iter().chain(&book.prior).find(|p| p.day == day && p.job == Job::Light));
        let square_paid = match (&r.square, square) {
            (Some(s), Some(p)) if s.paid_centimes == p.power && s.maintenance_centimes == p.wage
                && p.power > 0 && p.power as u64 <= demand::precise_expense(KWH, r.retail_ticks_per_mwh) => p.power,
            (None, None) => 0,
            _ => return false,
        };
        let Some(invoice) = r.avenue_paid_centimes.checked_add(square_paid) else { return false };
        let rate = r.retail_ticks_per_mwh as f64 / PRICE_SCALE as f64 * (1. - RETAIL_COMMISSION);
        // Mirror the original invoice's order of operations at half-centime ties.
        let lot = r.refit_lot_kwh.unwrap_or(LOT) as f64;
        let delivered_lots = if public == 0 {
            (signed as f64 / 1000. * 1000. / lot).min(r.lots as f64)
        } else { r.home_sent_kwh as f64 / LOT as f64 };
        let domestic = rate * lot / 1000. * delivered_lots;
        r.wholesale_invoice_centimes == (domestic + invoice as f64).round() as i64
            && self.goods.get(POWER).is_some_and(|row| row.produced * 1000. + 1e-6 >= r.generated_kwh as f64)
    }

    pub(crate) fn close_clichy_shift(&mut self, lighting: bool, settlement: bool, entry: bool) -> io::Result<()> {
        self.last_clichy = None;
        let Some(power) = self.power.as_mut() else { return Ok(()) };
        let Some(circuits) = power.circuits.as_mut() else { return Ok(()) };
        let Some(line) = circuits.contract.as_mut() else { return Ok(()) };
        let (lots, refit_lot_kwh) = match (line.direct_batches, line.refit_batches) {
            (Some(n), None) => (n, None),
            (None, Some((n, lot))) => (n, Some(lot)),
            (None, None) => return Ok(()),
            _ => return Err(invalid("overlapping Clichy meter readings")),
        };
        let signed = line.units();
        let receipt = line.receipt.as_mut().ok_or_else(|| invalid("missing Clichy meter receipt"))?;
        let opening_ticks = receipt.prepayment.ok_or_else(|| invalid("missing Clichy balance"))?.opening_ticks;
        let station = circuits.generator_dispatch.get(FIRM).ok_or_else(|| invalid("missing Clichy invoice"))?;
        let generated = power.generation_milli_mwh.get(FIRM).copied()
            .filter(|&q| q > 0 && (refit_lot_kwh.is_some() || q <= 600))
            .ok_or_else(|| invalid("invalid Clichy generation"))? as u64;
        let avenue = circuits.avenue.as_ref().filter(|a| a.delivered_kwh > 0);
        let avenue_kwh = avenue.map_or(0, |a| a.delivered_kwh);
        let square = circuits.square.as_deref().filter(|s| s.delivered_kwh > 0)
            .map(|s| SquareReading { kwh: s.delivered_kwh, paid_centimes: s.paid_centimes,
                maintenance_centimes: s.maintenance_centimes });
        let (home, peak_w) = if let Some(lot) = refit_lot_kwh {
            let sent = circuits.residential_supply_milli_mwh;
            let spill = circuits.replacement_spill_kwh.ok_or_else(|| invalid("missing Clichy spill"))?;
            if avenue.is_some() || square.is_some() || sent < 0 || spill < 0
                || sent.checked_add(spill) != Some(generated as i64)
                || lot.checked_mul(lots as u64) != Some(generated)
                || signed.min(generated) != sent as u64 {
                return Err(invalid("invalid Clichy replacement delivery"));
            }
            (sent as u64, circuits.replacement_entry_peak_w.ok_or_else(|| invalid("missing Clichy entry peak"))?)
        } else {
            let home = generated.checked_sub(avenue_kwh + square.as_ref().map_or(0, |s| s.kwh))
                .ok_or_else(|| invalid("Clichy feeder overdraw"))?;
            (home, lighting::shift_peak(power.day, home, avenue_kwh > 0, lighting, square.is_some())
                .ok_or_else(|| invalid("Clichy dispatch outside the metered window"))?)
        };
        let reading = Box::new(ShiftMeter {
            day: power.day, lots, original_batches: line.original_batches, refit_lot_kwh,
            generated_kwh: generated, home_sent_kwh: home,
            signed_kwh: line.signed_kwh, purchased_kwh: circuits.residential_purchase_milli_mwh_by_class,
            retail_ticks_per_mwh: line.retail_ticks_per_mwh, opening_ticks,
            retail_paid_centimes: power.paid_centimes_by_class, avenue_kwh,
            avenue_paid_centimes: avenue.map_or(0, |a| a.paid_centimes),
            maintenance_centimes: avenue.map_or(0, |a| a.maintenance_centimes),
            wholesale_invoice_centimes: station.wholesale_invoice_centimes,
            peak_w,
            square,
            wire_loss_wh: None,
        });
        if settlement && refit_lot_kwh.is_none() {
            receipt.watch = Some(Box::new(Watch::settle(&reading, station, entry)?));
        }
        receipt.dispatch = Some(reading.clone());
        self.last_clichy = Some(reading);
        Ok(())
    }
}
