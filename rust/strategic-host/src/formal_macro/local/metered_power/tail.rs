//! V51 tries a smaller unsigned tail after both individual offers fail.
//! V90 can also improve a single provisional block at the same tariff.
use super::*;
use crate::formal_macro::paris_lighting::{
    arcs::{ArcService, KWH}, carbon::square::PublicRoom,
};

fn accepted(service: &ArcService) -> bool {
    matches!(service.status, "quoted" | "accepted")
}

// A partial run is apportioned again by the ordinary checkout. Rounding
// the larger order can otherwise cost one class a previously signed kWh.
fn loss(base: [u64; 5], order: [u64; 5], lot: u64) -> u64 {
    let mut lost = 0;
    for n in 1..=base.iter().sum::<u64>().div_ceil(lot) {
        let old = demand::allocate_stock(n * lot, base);
        let new = demand::allocate_stock(n * lot, order);
        lost += (0..5).map(|i| old[i].saturating_sub(new[i])).sum::<u64>();
    }
    lost
}

pub(super) fn extend(base: [u64; 5], spare: [u64; 5], extra: u64, lot: u64) -> Option<[u64; 5]> {
    if extra == 0 { return Some(base); }
    let increment = demand::allocate_stock(extra, spare);
    let mut proposed = std::array::from_fn(|i| base[i] + increment[i]);
    let weight = spare.iter().map(|&q| u128::from(q)).sum::<u128>();
    // Only a strict reduction in lost entitlements permits another step.
    // Tie-break by the smallest deviation from proportional extra demand.
    let mut lost = loss(base, proposed, lot);
    while lost > 0 {
        let mut best = None;
        for from in 0..5 {
            if proposed[from] == base[from] { continue; }
            for to in 0..5 {
                if from == to || proposed[to] - base[to] >= spare[to] { continue; }
                let mut trial = proposed;
                trial[from] -= 1;
                trial[to] += 1;
                let missing = loss(base, trial, lot);
                if missing >= lost { continue; }
                let deviation = (0..5).map(|i| (u128::from(trial[i] - base[i]) * weight)
                    .abs_diff(u128::from(extra) * u128::from(spare[i]))).sum::<u128>();
                let rank = (missing, deviation, trial);
                if best.is_none_or(|old| rank < old) { best = Some(rank); }
            }
        }
        let (next, _, trial) = best?;
        lost = next;
        proposed = trial;
    }
    Some(proposed)
}

impl MeterContract {
    pub(super) fn protected_homes(&self, offered: [u64; 5], lot: u64) -> Option<[u64; 5]> {
        if loss(self.signed_kwh, offered, lot) == 0 { return Some(offered); }
        let extra = offered.iter().sum::<u64>().checked_sub(self.units())?;
        let spare = std::array::from_fn(|i| self.affordable_kwh[i].saturating_sub(self.signed_kwh[i]));
        extend(self.signed_kwh, spare, extra, lot)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn fit_public_tail(&mut self, node: &LocalMarket, day: i64,
        avenue: &mut Option<Box<ArcService>>, square: &mut Option<Box<ArcService>>,
        ledger: &Ledger, market: &str, capacity: i64, lot: u64, material: f64,
        payroll: impl Fn(i64) -> f64, spot: impl Fn(i64) -> f64,
        room: PublicRoom, commit: bool, previous: Option<(bool, i64, u64)>) {
        let signed = self.units();
        if signed == 0 || self.batches <= 0 || capacity < self.batches || self.minute / 1440 != day || lot != 60
            || avenue.iter().chain(square.iter()).any(|s| accepted(s) || s.joint) { return; }
        let street_ok = avenue.as_deref().is_some_and(|s| !s.square && avenue::ready(node, s, day));
        let park_ok = square.as_deref().is_some_and(|s| s.square && avenue::ready(node, s, day));
        if !street_ok && !park_ok { return; }
        let maximum = self.affordable_kwh.iter().sum::<u64>().min(dispatch::lighting::home_limit(day, true));
        if maximum <= signed { return; }
        // The first public block can open at most one more batch. Skip
        // larger domestic tails before doing any class apportionment.
        let through = (self.batches + 1).min(capacity) as u64 * lot;
        let top = (maximum - 1).min(through.saturating_sub(KWH));
        let remaining = std::array::from_fn(|i| self.affordable_kwh[i].saturating_sub(self.signed_kwh[i]));
        let mut best = None;
        let mut most = previous.map_or(signed, |(_, _, homes)| homes + KWH);
        // Descending order preserves more domestic kWh at equal total output.
        // Never re-apportion an accepted class's original quantity.
        for homes in (signed..=top).rev() {
            if homes + 2 * KWH <= most { break; }
            let Some(eligible) = extend(self.signed_kwh, remaining, homes - signed, lot) else { continue };
            let mut line = self.clone();
            let mut street = avenue.clone();
            let mut park = square.clone();
            let mut earlier = 0;
            let mut free = room;
            let mut count = 0_u64;
            for (order, ready) in [(street.as_deref_mut(), street_ok), (park.as_deref_mut(), park_ok)] {
                let Some(order) = order.filter(|_| ready) else { continue };
                if dispatch::lighting::shift_peak(day, homes, earlier > 0 || !order.square,
                    true, order.square).is_none() {
                    order.status = "outside_direct_shift";
                    continue;
                }
                line.add_avenue(order, eligible, ledger, market, capacity, lot, material,
                    &payroll, &spot, free.sales, commit, earlier, Some(free));
                if accepted(order) {
                    earlier = order.quoted_centimes;
                    let Some(next) = free.after(earlier, order.maintenance_centimes) else { return };
                    free = next;
                    count += 1;
                }
            }
            if count == 0 && street_ok && park_ok {
                if let (Some(a), Some(b)) = (street.as_deref_mut(), park.as_deref_mut()) {
                    line.joint_tail(a, b, eligible, ledger, market, capacity, lot, material,
                        &payroll, &spot, room, commit);
                    if a.joint && b.joint { count = 2; }
                }
            }
            if let Some((was_square, price, _)) = previous {
                let original = if was_square { &park } else { &street };
                if count != 2 || original.as_deref().is_none_or(|s| s.quoted_centimes != price) {
                    continue;
                }
            }
            if count > 0 && homes + count * KWH > most {
                most = homes + count * KWH;
                best = Some((line, street, park));
            }
        }
        // No holds, factory commitments or carbon postings during the search.
        if let Some((line, street, park)) = best {
            *self = line;
            *avenue = street;
            *square = park;
        }
    }
}
