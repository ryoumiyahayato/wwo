//! One closing round only. The queue owns no quote, payment, cargo or slot.
//! Every visit goes through the normal site review and settlement.
use super::*;

struct Paid {
    hold: String,
    first: i64,
    last: i64,
}

struct Deferred {
    target: String,
    payer: String,
    paid_milli: i64,
}

pub(super) struct Queue {
    day: i64,
    paid: BTreeMap<String, Paid>,
    pending: BTreeMap<String, Deferred>,
    residual: bool,
}

// The underlying maps are ordered by firm. Rotate inside one priority
// class only. Skipped reviews cannot put a later class ahead of an older bill.
fn rotate(day: i64, mut group: Vec<String>) -> Vec<String> {
    if group.len() > 1 {
        let shift = day.rem_euclid(group.len() as i64) as usize;
        group.rotate_left(shift);
    }
    group
}

impl Queue {
    pub(super) fn open(world: &InitialWorld, lines: &BTreeMap<String, Line>,
        occupied: &BTreeSet<String>) -> (Self, Vec<String>) {
        let day = world.clock.current_day();
        let mut queue = Self { day, paid: BTreeMap::new(), pending: BTreeMap::new(), residual: false };
        let mut first = BTreeMap::<i64, Vec<String>>::new();
        let mut reviews = Vec::new();
        let mut fresh = Vec::new();
        for (firm, line) in lines {
            let plant = &line.plant;
            let org = plant.organization();
            // A paid delivery or an installation in progress never competes
            // with new orders for the last unsold machine.
            if line.state.retrofit().is_some() {
                reviews.push(firm.clone());
                continue;
            }
            if occupied.contains(&org) {
                let paid = world.pending_kit(&org).and_then(|order| {
                    if !order.staged() || order.ready || order.machinery <= 0 { return None; }
                    let options = catalog().site_options(&plant.recipe, order.lines, plant.batch_scale());
                    let target = options.method(&order.target).ok()?;
                    if !order.part_paid(plant.method.as_ref()?, target) { return None; }
                    let first = world.kit_purchase_day(&order.key)?;
                    let last = world.last_kit_day(&order)?;
                    (first <= last && last < day).then_some(Paid { hold: order.key, first, last })
                });
                if let Some(stamp) = paid {
                    first.entry(stamp.first).or_default().push(firm.clone());
                    queue.paid.insert(firm.clone(), stamp);
                } else {
                    reviews.push(firm.clone());
                }
            } else {
                fresh.push(firm.clone());
            }
        }
        // Dates only determine who may ask first. The original receipt,
        // account, title, purpose and actual remainder are checked on review.
        for group in first.into_values() { reviews.extend(rotate(day, group)); }
        reviews.extend(rotate(day, fresh));
        (queue, reviews)
    }

    pub(super) fn residual(&self) -> bool { self.residual }

    pub(super) fn same_project(&self, firm: &str, hold: Option<&str>) -> bool {
        self.paid.get(firm).map(|p| p.hold.as_str()) == hold
    }

    // Called only after the ordinary complete purchase failed, or after a
    // paid project's entire remaining bill could not be quoted. Never carry
    // the first pass's available cash or projected transport cost forward.
    pub(super) fn defer(&mut self, firm: &str, target: &str, payer: &str, paid_milli: i64) {
        if self.residual || self.paid.contains_key(firm) != (paid_milli > 0) { return; }
        self.pending.entry(firm.to_owned()).or_insert_with(|| Deferred {
            target: target.to_owned(), payer: payer.to_owned(), paid_milli,
        });
    }

    pub(super) fn permits(&self, firm: &str, target: &str, payer: &str, paid_milli: i64) -> bool {
        self.residual && self.pending.get(firm).is_some_and(|d|
            d.target == target && d.payer == payer && d.paid_milli == paid_milli)
    }

    pub(super) fn remaining(&mut self) -> Vec<String> {
        if self.residual { return Vec::new(); }
        self.residual = true;
        let mut dates = BTreeMap::<(i64, i64), Vec<String>>::new();
        let mut fresh = Vec::new();
        for firm in self.pending.keys() {
            if let Some(stamp) = self.paid.get(firm) {
                dates.entry((stamp.last, stamp.first)).or_default().push(firm.clone());
            } else {
                fresh.push(firm.clone());
            }
        }
        let mut order = Vec::with_capacity(self.pending.len());
        for group in dates.into_values() { order.extend(rotate(self.day, group)); }
        order.extend(rotate(self.day, fresh));
        order
    }
}
