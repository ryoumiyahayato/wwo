//! Avenue de Clichy. Only the three documented-size complete strings are
//! modelled. The remaining two lamps have no inferred wiring or demand.
use crate::formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT};
use serde::Serialize;
use std::{collections::BTreeMap, io};

const STRINGS: u64 = 3;
const PER_STRING: u64 = 8;
pub(crate) const LAMPS: u64 = STRINGS * PER_STRING;
const MINUTES: u64 = 50;
pub(crate) const KWH: u64 = STRINGS * 440 * 10 * MINUTES / 60_000;
const ARC_KWH: u64 = LAMPS * 45 * 10 * MINUTES / 60_000;

/// Current physical lot and its settled receipts. A restored world can show
/// a completed delivery without reconstructing a quote that never cleared.
#[derive(Serialize)]
pub struct ClichyAvenueService {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<super::carbon::Grant>,
    pub owner: String,
    pub opened: i64,
    pub revoked: bool,
    pub appropriation: i64,
    pub available_centimes: i64,
    pub plant: &'static str,
    pub stage: &'static str,
    pub mix_day: Option<i64>,
    pub delivery_day: Option<i64>,
    pub coal_kg: i64,
    pub coke_kg: i64,
    pub materials_centimes: i64,
    pub works_hours: u32,
    pub works_wage_centimes: i64,
    pub remaining_mm: [f64; 2],
    pub lit_nights: usize,
    pub last_lit_day: Option<i64>,
    pub last_invoice_centimes: Option<i64>,
    pub last_maintenance_centimes: Option<i64>,
    pub delivered_today_kwh: u64,
    pub lamps_today: u64,
    pub minutes_today: u64,
    pub arc_today_kwh: u64,
    pub regulator_today_kwh: u64,
    pub dispatch: Option<&'static str>,
}

impl ClichyAvenueService {
    pub(crate) fn from_book(book: &super::carbon::CarbonBook, day: i64,
        dispatch: Option<&ArcService>) -> Self {
        use super::carbon::{Job, PLANT};
        let supply = book.lot.iter().filter(|p| p.job != Job::Light);
        let input = |id: &str| supply.clone().flat_map(|p| p.job.inputs().iter())
            .filter_map(|&(g,q)| (g == id).then_some(q)).sum();
        let last = book.lot.last().filter(|p| p.job == Job::Light);
        let lit = u64::from(last.is_some_and(|p| p.day == day));
        let stage = match book.lot.last().map(|p| p.job) {
            None => "empty",
            Some(Job::Mix) => "pressed",
            Some(Job::Fire) => "first_firing",
            Some(Job::Refire) => "second_firing",
            Some(Job::Carry | Job::Light) if book.spent() => "spent",
            Some(Job::Carry | Job::Light) => "delivered",
        };
        Self {
            scope: book.scope,
            owner: book.owner.clone(), opened: book.opened, revoked: book.revoked,
            appropriation: book.appropriation,
            available_centimes: if book.revoked { 0 } else { book.available(day) },
            plant: PLANT, stage, mix_day: book.lot.first().map(|p| p.day),
            delivery_day: book.lot.get(3).map(|p| p.day),
            coal_kg: input("coal"), coke_kg: input("coke"),
            materials_centimes: supply.clone().flat_map(|p| &p.goods).copied().fold(0, i64::saturating_add),
            works_hours: supply.clone().map(|p| p.job.hours()).sum(),
            works_wage_centimes: supply.map(|p| p.wage).fold(0, i64::saturating_add),
            remaining_mm: book.remaining().map(|v| f64::from(v) / 60.),
            lit_nights: book.lot.len().saturating_sub(4),
            last_lit_day: last.map(|p| p.day), last_invoice_centimes: last.map(|p| p.power),
            last_maintenance_centimes: last.map(|p| p.wage), delivered_today_kwh: lit * KWH,
            lamps_today: lit * LAMPS, minutes_today: lit * MINUTES, arc_today_kwh: lit * ARC_KWH,
            regulator_today_kwh: lit * (KWH - ARC_KWH),
            dispatch: dispatch.filter(|a| a.day == day).map(|a| a.status),
        }
    }
}

// Dispatch is booked at midnight. Only the preceding evening within the
// station's own shift is available, never the following morning's darkness.
pub(crate) fn evening_window(day: i64, shift_hours: i64) -> bool {
    day > 0 && shift_hours > 0 && shift_hours * 60 >= MINUTES as i64
        && 1440 - super::twilight(day - 1, true) >= MINUTES as u32
}

/// Volatile authorization for one day. No municipal funds are available
/// to the generator before delivery. The domestic quote and the municipal
/// invoice must stay separate even when the same shift supplies both.
#[derive(Clone, Serialize)]
pub struct ArcService {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) joint: bool,
    #[serde(skip)]
    pub(crate) square: bool,
    pub day: i64,
    #[serde(skip)]
    pub(crate) owner: String,
    #[serde(skip)]
    pub(crate) ceiling_centimes: i64,
    pub maintenance_centimes: i64,
    pub retail_ceiling_centimes: u64,
    pub status: &'static str,
    pub quoted_centimes: i64,
    pub paid_centimes: i64,
    pub delivered_kwh: u64,
    pub lamps: u64,
    pub minutes: u64,
    pub arc_kwh: u64,
    pub regulator_kwh: u64,
    #[serde(skip)]
    held: i64,
    #[serde(skip)]
    pub(crate) closed: bool,
}

impl ArcService {
    pub(crate) fn authorized(day: i64, owner: &str, ceiling: i64, maintenance_centimes: i64) -> Self {
        Self {
            day, owner: owner.into(), ceiling_centimes: ceiling, status: "authorized", maintenance_centimes,
            square: false,
            joint: false,
            retail_ceiling_centimes: 0, quoted_centimes: 0, paid_centimes: 0, delivered_kwh: 0, lamps: 0,
            minutes: 0, arc_kwh: 0, regulator_kwh: 0, held: 0, closed: false,
        }
    }

    fn id(&self) -> String {
        if self.square { super::carbon::square::key(super::carbon::Job::Light, self.day) }
        else { format!("avenue-clichy:power:{}", self.day) }
    }
    fn payer(&self) -> String { format!("account:treasury:{}", self.owner) }

    /// Called on a fresh copy for each pass. Even when unused output covers
    /// the request, the municipality pays at least the home wholesale price.
    /// An extra batch has to recover its own incremental cost and pass the
    /// normal invoice rounding check. No annual franchise fee is added.
    pub(crate) fn quote(&mut self, ledger: &Ledger, market: &str, cost_increment: f64,
        home_rate: f64, retail_ceiling: u64, minimum_invoice: i64, commit: bool, available: i64) -> bool {
        if self.held != 0 || !cost_increment.is_finite() || !home_rate.is_finite()
            || home_rate <= 0. || cost_increment >= MAX_AMOUNT as f64 { return false; }
        let price = (cost_increment.floor() as i64).saturating_add(1)
            .max((home_rate * KWH as f64 / 1000.).ceil() as i64).max(minimum_invoice).max(1);
        self.quoted_centimes = price;
        self.retail_ceiling_centimes = retail_ceiling;
        // The concession cannot transfer a loss-making tail to the city.
        // Cap the energy bill at the current household retail equivalent.
        if price as u64 > retail_ceiling {
            self.status = "above_retail_ceiling";
            return false;
        }
        let payer = self.payer();
        let total = price.saturating_add(self.maintenance_centimes);
        if total > self.ceiling_centimes || price > available
            || ledger.default_account(&self.owner).is_none_or(|a| a.account_id != payer || a.available < total)
            || ledger.room_for_receipt(&Ledger::market_account_id(market)).unwrap_or(MAX_AMOUNT) < price {
            self.status = "insufficient_funds";
            return false;
        }
        self.status = if commit { "accepted" } else { "quoted" };
        true
    }

    pub(crate) fn reserve(&mut self, ledger: &mut Ledger) -> io::Result<()> {
        if self.held > 0 || self.closed { return Err(io::Error::other("duplicate Avenue order")); }
        if self.status == "accepted" {
            let total = self.quoted_centimes + self.maintenance_centimes;
            ledger.reserve(&self.id(), &self.payer(), total)?;
            self.held = total;
        }
        Ok(())
    }

    pub(crate) fn release(&mut self, ledger: &mut Ledger) -> io::Result<()> {
        if self.held > 0 {
            ledger.release(&self.id(), self.held)?;
            self.held = 0;
            self.status = "not_delivered";
        }
        Ok(())
    }

    /// Call after checking the dated carbon lot and maintenance. The caller
    /// consumes the lot and records seller receipts only for a positive result.
    pub(crate) fn deliver(&mut self, ledger: &mut Ledger, market: &str, minute: i64,
        generated: u64, signed_home: u64) -> io::Result<i64> {
        if self.held <= 0 { return Ok(0); }
        if minute / 1440 != self.day || generated.saturating_sub(signed_home) < KWH {
            self.release(ledger)?;
            return Ok(0);
        }
        let id = self.id();
        let bill = format!("{id}:delivery");
        let wage = format!("{id}:pay");
        let worker = ledger.opening_class_account(super::CENTER, 0)?;
        let maintenance = PaymentLeg {
            id: &wage, from: &self.payer(), to: &worker,
            amount: self.maintenance_centimes, kind: "wage", reference: super::CENTER,
        };
        let payment = PaymentLeg {
            id: &bill, from: &self.payer(), to: &Ledger::market_account_id(market),
            amount: self.quoted_centimes, kind: "goods", reference: "electricity_service",
        };
        ledger.with_market_seller(market, |l| l.batch_payment(&id, &[payment, maintenance], minute,
            &BTreeMap::from([(id.as_str(), self.held)])))?;
        self.record_delivery();
        Ok(self.paid_centimes)
    }

    fn record_delivery(&mut self) {
        self.paid_centimes = self.quoted_centimes;
        self.held = 0;
        self.status = "delivered";
        self.closed = true;
        self.lamps = if self.square { super::batignolles::LAMPS } else { LAMPS };
        self.minutes = if self.square { super::batignolles::MINUTES } else { MINUTES };
        self.delivered_kwh = KWH;
        self.arc_kwh = if self.square { super::batignolles::ARC_KWH } else { ARC_KWH };
        self.regulator_kwh = if self.square { super::batignolles::REGULATOR_KWH } else { KWH - ARC_KWH };
    }

    pub(crate) fn deliver_joint(&mut self, square: &mut Self, ledger: &mut Ledger,
        market: &str, minute: i64) -> io::Result<()> {
        if !self.joint || !square.joint || self.square || !square.square
            || self.owner != square.owner || self.day != square.day || self.day * 1440 != minute
            || [&*self, &*square].iter().any(|s| s.held <= 0 ||
                s.held != s.quoted_centimes + s.maintenance_centimes || s.closed) {
            return Err(io::Error::other("invalid paired Clichy reservation"));
        }
        let worker = ledger.opening_class_account(super::CENTER, 0)?;
        let payer = self.payer();
        let seller = Ledger::market_account_id(market);
        let a = self.id();
        let b = square.id();
        let ids = [format!("{a}:pay"), format!("{a}:delivery"), format!("{b}:pay"), format!("{b}:delivery")];
        let legs = [
            PaymentLeg { id: &ids[0], from: &payer, to: &worker, amount: self.maintenance_centimes,
                kind: "wage", reference: super::CENTER },
            PaymentLeg { id: &ids[1], from: &payer, to: &seller, amount: self.quoted_centimes,
                kind: "goods", reference: "electricity_service" },
            PaymentLeg { id: &ids[2], from: &payer, to: &worker, amount: square.maintenance_centimes,
                kind: "wage", reference: super::CENTER },
            PaymentLeg { id: &ids[3], from: &payer, to: &seller, amount: square.quoted_centimes,
                kind: "goods", reference: "electricity_service" },
        ];
        let releases = BTreeMap::from([(a.as_str(), self.held), (b.as_str(), square.held)]);
        ledger.with_market_seller(market, |l| l.batch_payment(&a, &legs, minute, &releases))?;
        self.record_delivery();
        square.record_delivery();
        Ok(())
    }
}
