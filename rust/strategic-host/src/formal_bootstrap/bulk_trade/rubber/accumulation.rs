//! A price test for a single future consignment. Only the first shift can be
//! requested today. Every later clearing starts from actual stock and cash.
use super::MINUTES_PER_DAY;
use crate::formal_macro::warehouse::{Warehouse, base_loss_bp};

pub(super) fn project(store: &Warehouse, now: i64, shelf: f64, room: f64,
    shift: f64, delay: i64, cart: i64, haul: i64, days: f64) -> Option<(f64, i64, i64)> {
    // No more than the local rubber working horizon, or one freight slot.
    // The buyer's uncovered volume and the collector's float already cap room.
    let room = room.min((1. - shelf).max(0.));
    let funded = if cart > 0 { haul / cart } else { 30 };
    let shifts = 30.min(funded).min((room / shift).ceil() as i64)
        .min((days.floor() as i64).saturating_sub(delay).saturating_sub(1));
    if shifts < 2 { return None; }
    let travel = delay.checked_add(1)?;
    let elapsed = shifts.checked_add(travel)?;
    let next = now.checked_add(elapsed.checked_mul(MINUTES_PER_DAY)?)?;
    let bp = base_loss_bp("natural_rubber")?;
    let outside = (1. - f64::from(bp) / 10_000.).powf(travel as f64);
    let exposed = 1. - store.loss_rate(bp, 1.);
    // Midnight loss precedes unloading. A shift collected on day k loads
    // at k+1 and enters the shelf at k+1+delay, after that day's outside loss.
    // Pending goods reduce room but have no guaranteed unloading date.
    let mut available = shelf * exposed.powf(elapsed as f64);
    for k in 1..=shifts {
        let units = (room - (k - 1) as f64 * shift).clamp(0., shift);
        available += units * outside * exposed.powf((shifts - k) as f64);
    }
    Some((available, next, cart.checked_mul(shifts)?))
}
