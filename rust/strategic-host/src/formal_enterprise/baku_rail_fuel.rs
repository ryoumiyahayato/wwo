//! One still lot, valid only between its closing shift and the next boundary.
//! No opening balance, general inventory, export offer or refundable fuel.
use super::{branobel::{CRUDE_KG, RESIDUAL_KG}, StillFuelShift};
use crate::formal_clock::MINUTES_PER_DAY;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) const SEGMENT: &str = "rail:az_baku__ge_tiflis";
pub(crate) const SELLER: &str = "account:branobel";
pub(crate) const PREFIX: &str = "baku-still-fuel:";
const CHARGE_KG: i64 = 335;
const AVAILABLE_KG: i64 = RESIDUAL_KG - CHARGE_KG;

// Engineering Chemistry, p.139. Lower observation on a different Russian
// railway, 7,223 lb / 194 miles for 400 gross long tons. Attribute only
// the net cargo over 340 miles. No allowance for wagon tare or unused slots.
fn attributable_kg(net_grams: i64) -> i64 {
    (i128::from(net_grams.max(0)) * 7223 * 340 / (194 * 400 * 2240 * 1000_i128)) as i64
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Lot {
    pub(crate) day: i64,
    pub(crate) withdrawn: bool,
    pub(crate) issues: BTreeMap<u64, Issue>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Issue {
    pub(crate) leg: usize,
    pub(crate) minute: i64,
    pub(crate) net_grams: i64,
    pub(crate) kg: i64,
    pub(crate) paid: i64,
    pub(crate) fare: i64,
    pub(crate) prices: Prices,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Prices {
    pub(crate) kerosene_ticks: i64,
    pub(crate) coal_ticks: i64,
}

impl Prices {
    pub(crate) fn invoice(self, kg: i64) -> Option<i64> {
        if self.kerosene_ticks <= 0 || self.coal_ticks <= 0 || !(1..=AVAILABLE_KG).contains(&kg) {
            return None;
        }
        // Baku domestic prices: 16 kopeks per 16 kg vs 22.6 per 16.3805 kg.
        // Compare exact unit prices before either bill rounds up to a centime.
        let ask = self.kerosene_ticks as u128 * 163_805;
        let ceiling = self.coal_ticks as u128 * 100;
        if ask * 67 > ceiling * 226_000 { return None; }
        let bill = |numerator: u128, denominator: u128| {
            (numerator * kg as u128).div_ceil(denominator * 1000 * crate::formal_macro::PRICE_SCALE as u128)
        };
        let amount = bill(ask, 226_000);
        (amount <= bill(ceiling, 67)).then(|| i64::try_from(amount).ok()).flatten()
    }
}

impl Issue {
    pub(crate) fn reference(&self) -> String {
        format!("{SEGMENT}:{}:{}:{}:{}:{}:{}", self.leg, self.net_grams, self.kg, self.fare,
            self.prices.kerosene_ticks, self.prices.coal_ticks)
    }
}

impl Lot {
    // Called once from the successful original Branobel shift only. Never
    // reconstruct an unspent lot from the shift on loading a save.
    pub(crate) fn close(shift: &StillFuelShift) -> Option<Self> {
        (shift.day > 0 && shift.crude_kg == CRUDE_KG && shift.residue_limit_kg == RESIDUAL_KG
            && shift.retained_kg == CHARGE_KG).then(|| Self {
                day: shift.day, withdrawn: false, issues: BTreeMap::new(),
            })
    }

    pub(crate) fn remaining(&self) -> Option<i64> {
        let left = self.issues.values().try_fold(AVAILABLE_KG, |left, row| {
            (row.kg > 0 && row.kg <= left).then(|| left - row.kg)
        })?;
        Some(if self.withdrawn { 0 } else { left })
    }

    pub(crate) fn valid_at(&self, now: i64, paid: impl Fn(u64, &Issue) -> bool) -> bool {
        self.day > 0 && now / MINUTES_PER_DAY == self.day && self.remaining().is_some()
            && self.issues.iter().all(|(&id, row)| id > 0 && row.minute <= now
                && row.minute / MINUTES_PER_DAY == self.day && row.paid > 0
                && row.kg <= attributable_kg(row.net_grams) && row.paid <= row.fare
                && row.prices.invoice(row.kg) == Some(row.paid) && paid(id, row))
    }

    // Only at boarding, after checking public carriage, original owner and
    // direction. A rejected sale leaves the existing train service intact.
    // The callback must reject an existing receipt, even an identical one.
    pub(crate) fn board(&mut self, ticket: u64, leg: usize, minute: i64, net_grams: i64,
        prices: Prices, fare: i64, retained: i64, free: i64,
        pay: impl FnOnce(&Issue) -> bool) -> Option<i64> {
        if self.withdrawn || ticket == 0 || self.day <= 0 || minute / MINUTES_PER_DAY != self.day
            || self.issues.contains_key(&ticket) { return None; }
        let kg = self.remaining()?.min(attributable_kg(net_grams));
        if kg == 0 { return None; }
        let paid = prices.invoice(kg)?;
        let issue = Issue { leg, minute, net_grams, kg, paid, fare, prices };
        if paid > fare.min(retained).min(free) || !pay(&issue) { return None; }
        self.issues.insert(ticket, issue);
        Some(paid)
    }
}
