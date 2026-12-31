//! Maréchal pp. 370, 373, 377. The municipal contract identifies the
//! square, supplier and ten 10 A arcs. The five pairs on 110 V and
//! the 22:00–24:00 request are model assumptions, not a tariff or hours
//! observed at the square. Only a complete dark interval is admissible.
use super::{arcs, twilight};

const STRINGS: u64 = 5;
const AMPS: u64 = 10;
pub(crate) const LAMPS: u64 = STRINGS * 2;
pub(crate) const MINUTES: u64 = 120;
pub(crate) const POWER_W: u64 = STRINGS * 110 * AMPS;
pub(crate) const KWH: u64 = POWER_W * MINUTES / 60_000;
pub(crate) const ARC_KWH: u64 = LAMPS * 45 * AMPS * MINUTES / 60_000;
pub(crate) const REGULATOR_KWH: u64 = KWH - ARC_KWH;

/// Only accepted whole municipal blocks may follow the paid domestic
/// order. The sale and the generation journal use identical breakpoints.
#[derive(Clone, Copy)]
pub(crate) struct PublicOrders {
    pub(crate) joint: bool,
    pub(crate) home: u64,
    pub(crate) avenue: i64,
    pub(crate) square: i64,
}

impl PublicOrders {
    pub(crate) fn total(self) -> u64 {
        self.home + u64::from(self.avenue > 0) * arcs::KWH + u64::from(self.square > 0) * KWH
    }

    pub(crate) fn supply(self, capacity: u64) -> (u64, i64) {
        let mut output = capacity.min(self.home);
        if self.joint && capacity < self.total() { return (output, 0); }
        let mut invoice = 0;
        for (price, units) in [(self.avenue, arcs::KWH), (self.square, KWH)] {
            if price <= 0 { continue; }
            if capacity - output < units { break; }
            output += units;
            invoice += price;
        }
        (output, invoice)
    }
}

pub(crate) fn dark_request(day: i64) -> bool {
    day > 0 && u64::from(twilight(day - 1, true)) <= 1440 - MINUTES
}

/// The domestic load stops at 23:00. It can overlap the square but
/// never the 23:10 avenue. The two public strings can overlap each other.
/// This is a load calculation only. Authorization, paid deliveries and
/// the station's joint fuel, payroll and capacity constraints still apply.
pub(crate) fn public_load(day: i64, domestic_w: u64, avenue: bool, square: bool)
    -> Option<(u64, u64)> {
    if day <= 0 || square && !dark_request(day) || avenue && !arcs::evening_window(day, 8) {
        return None;
    }
    let street_w = if avenue { arcs::KWH * 60_000 / 50 } else { 0 };
    let square_w = if square { POWER_W } else { 0 };
    let peak = domestic_w.max(street_w).checked_add(square_w)?;
    let public_kwh = u64::from(avenue) * arcs::KWH + u64::from(square) * KWH;
    Some((public_kwh, peak))
}

// Reconstruct from paid square service rows after the actual Carry.
// No stock lives here. A single delivery is permanently assigned to one
// destination. The avenue uses all 24 pairs, the square rotates ten at
// each service, preserving the four pairs left after the first two nights.
const PAIRS: usize = 24;
const ACTIVE: usize = LAMPS as usize;
const LENGTH: u32 = 3048 * 6; // sixtieths of a millimetre
const GRIP: u32 = 508 * 6;
const WEAR: [u32; 2] = [3048, 1524]; // 120 minutes at the existing 10 A rates
const USES: usize = ((LENGTH - GRIP) / WEAR[0]) as usize;
pub(crate) const SERVICES: usize = PAIRS * USES / ACTIVE;

pub(crate) fn remaining_pairs(paid_nights: usize) -> Option<[[u32; 2]; PAIRS]> {
    if paid_nights > SERVICES { return None; }
    let mut left = [[LENGTH; 2]; PAIRS];
    for slot in 0..paid_nights * ACTIVE {
        let pair = &mut left[slot % PAIRS];
        for (length, wear) in pair.iter_mut().zip(WEAR) {
            *length = length.checked_sub(wear)?;
            if *length < GRIP { return None; }
        }
    }
    Some(left)
}
