//! A price test for a single future consignment. Only the first shift can be
//! requested today. Every later clearing starts from actual stock and cash.
use super::MINUTES_PER_DAY;
use crate::formal_macro::warehouse::{Warehouse, base_loss_bp};

pub(super) struct Window {
    pub amount: f64,
    pub next: i64,
    pub haul_cost: i64,
    pub prior: f64,
    pub first: f64,
    pub yield_first: f64,
}

// Project paid arrivals before allocating the residual dock. Every load
// uses one loading shift and a distinct unloading shift after its journey.
pub(super) fn windows(store: &Warehouse, now: i64, stock: f64, protected: f64,
    room: f64, shift: f64, delay: i64, cart: i64, haul: i64, mut dock: Vec<(f64, f64)>,
    accumulate: bool) -> Vec<Window> {
    let mut out = Vec::new();
    if delay < 1 || delay >= dock.len() as i64 { return out; }
    let bp = base_loss_bp("natural_rubber").expect("rubber storage");
    let keep = 1. - store.loss_rate(bp, 1.);
    let travel = delay as usize + 1;
    let outside = (1. - f64::from(bp) / 10_000.).powi(travel as i32);
    let mut prior = stock;
    let mut fresh = 0.;
    let mut left = room;
    let mut first = 0.;
    let mut expense = 0_i64;
    for i in 0..dock.len() {
        // The first harvest is tomorrow. Loading is on the following day.
        prior = prior * keep + dock[i].0;
        if i < travel { continue; }
        let k = i - travel;
        if k >= 30 || (!accumulate && k > 0) || left < 0.001 { break; }
        let Some(cost) = expense.checked_add(cart).filter(|&v| v <= haul) else { break };
        let qty = left.min(shift).min(dock[k + 1].1).min(dock[i].1);
        if qty < 0.001 { break; }
        dock[k + 1].1 -= qty;
        dock[i].1 -= qty;
        if k == 0 { first = qty; }
        expense = cost;
        left -= qty;
        fresh = fresh * keep + qty * outside;
        if accumulate && k == 0 { continue; }
        let Some(next) = now.checked_add((i + 1) as i64 * MINUTES_PER_DAY) else { break };
        out.push(Window { amount: (prior + fresh - protected).clamp(0., 1.), next,
            haul_cost: expense, prior: prior - protected, first, yield_first: outside * keep.powi(k as i32) });
    }
    out
}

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
