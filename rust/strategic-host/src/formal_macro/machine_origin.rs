//! Proven minima for this close's paid withdrawals. No lien on the shelf.
use super::MacroEconomy;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct MachineClose(BTreeMap<String, Pool>);

#[derive(Default)]
struct Pool {
    tickets: Vec<u64>,
    withdrawn: i64,
    delivered: BTreeMap<String, i64>,
    machine_holds: BTreeMap<String, i64>,
    off_counter: i64,
    gross: i64,
    invalid: bool,
    issued: BTreeMap<String, i64>,
    opening: Option<i64>,
    total: Option<i64>,
    shelf: Option<f64>,
}

fn upper(units: f64) -> Option<i64> {
    let q = (units * 1000.).ceil();
    (units >= 0. && q < i64::MAX as f64).then_some(q as i64)
}

impl MachineClose {
    // One list per uninterrupted counter, never grouped by price or time.
    pub(crate) fn combined(self) -> impl Iterator<Item = (String, Vec<u64>, i64, BTreeMap<String, i64>)> {
        self.0.into_iter().filter_map(|(center, pool)| {
            let total = pool.total?;
            if pool.tickets.len() < 2 || pool.withdrawn > total { return None; }
            let mut makers = pool.delivered;
            makers.retain(|firm, made| pool.withdrawn - (total - *made)
                > pool.issued.get(firm).copied().unwrap_or(0));
            (!makers.is_empty()).then_some((center, pool.tickets, total, makers))
        })
    }

    pub(crate) fn output(&mut self, center: &str, firm: String, milli: i64) {
        if milli <= 0 { return; }
        let pool = self.0.entry(center.to_owned()).or_default();
        let made = pool.delivered.entry(firm).or_default();
        match made.checked_add(milli) {
            Some(n) => *made = n,
            None => pool.invalid = true,
        }
    }
    fn hold(&mut self, center: &str, maker: Option<&str>, milli: i64) {
        if milli <= 0 { return; }
        let Some(firm) = maker else { return };
        let Some(pool) = self.0.get_mut(center) else { return };
        let held = pool.machine_holds.entry(firm.to_owned()).or_default();
        match held.checked_add(milli) {
            Some(n) => *held = n,
            None => pool.invalid = true,
        }
    }
}

impl Pool {
    fn open(&mut self, gross: i64, held: i64, inventory: f64) {
        if self.invalid || !(0..=gross).contains(&held)
            || self.delivered.values().try_fold(0_i64, |a, &n| a.checked_add(n)) != Some(gross)
        { return; }
        // Only a hold backed by this maker's own shift can be attributed.
        // Every unknown diversion could have come from any one maker.
        let Some(recorded) = self.machine_holds.values().try_fold(0_i64, |a, &n| a.checked_add(n))
            .filter(|&n| n <= held) else { return };
        if held > 0 {
            let mut unknown = held - recorded;
            for (firm, &n) in &self.machine_holds {
                if let Some(made) = self.delivered.get_mut(firm).filter(|made| **made >= n) {
                    *made -= n;
                } else {
                    unknown += n;
                }
            }
            self.delivered.retain(|_, made| {
                *made = (*made - unknown).max(0);
                *made > 0
            });
        }
        self.off_counter = held;
        self.gross = gross;
        self.opening = upper(inventory);
    }

    fn counter(&mut self, produced: f64, inventory: f64) {
        self.total = self.opening.and_then(|opening| {
            let named = self.delivered.values().try_fold(0_i64, |a, &n| a.checked_add(n))?;
            // The market reports gross production. Round up before
            // subtracting the exact integer quantity kept off the shelf.
            let gross = upper(produced)?;
            if gross < self.gross { return None; }
            let produced = gross.checked_sub(self.off_counter)?;
            let total = opening.checked_add(produced)?;
            (produced >= named && total >= upper(inventory)?).then_some(total)
        });
        self.shelf = Some(inventory);
    }

    fn issue(&mut self, before: f64, after: f64, qty: i64, ticket: Option<u64>) -> BTreeMap<String, i64> {
        let mut marks = BTreeMap::new();
        let Some(total) = self.total else { return marks };
        if self.shelf != Some(before) || after != before - qty as f64 / 1000. || qty > total {
            self.total = None;
            return marks;
        }
        self.shelf = Some(after);
        if let Some(id) = ticket {
            if qty <= 0 || qty > total - self.withdrawn || self.tickets.last().is_some_and(|&last| last >= id) {
                self.total = None;
                return marks;
            }
            self.withdrawn += qty;
            self.tickets.push(id);
        }
        for (firm, &made) in &self.delivered {
            // Never assign an uncertain remainder to another ticket.
            let used = self.issued.entry(firm.clone()).or_default();
            let proven = (qty - (total - made)).min(made - *used);
            if proven > 0 {
                marks.insert(firm.clone(), proven);
                *used += proven;
            }
        }
        marks
    }
}

impl MacroEconomy {
    // Attribute a diversion already included in named_origin_milli. Payments
    // and returns of earlier lots do not change this shift's attributed holds.
    pub(crate) fn record_machine_hold(&mut self, center: &str, maker: Option<&str>, milli: i64) {
        if let Some(book) = self.machine_close.as_mut() { book.hold(center, maker, milli); }
    }

    // After factory inputs have been taken, before the market posts output.
    pub(crate) fn machine_opening(&mut self) {
        let Some(book) = &mut self.machine_close else { return };
        for (id, pool) in &mut book.0 {
            let Some(node) = self.local.get(id) else { continue };
            let Some(stock) = node.goods.get("machinery") else { continue };
            let Some(&gross) = self.industrial_output_milli.get(id).and_then(|m| m.get("machinery")) else { continue };
            let held = node.named_origin_milli.get("machinery").copied().unwrap_or(0);
            pool.open(gross, held, stock.inventory);
        }
    }

    // Include all anonymous workshop output. Giving every withdrawal the
    // entire competing supply also covers all intervening consumption/loss.
    pub(crate) fn machine_counter(&mut self) {
        let Some(book) = &mut self.machine_close else { return };
        for (id, pool) in &mut book.0 {
            let Some(stock) = self.local.get(id).and_then(|m| m.goods.get("machinery")) else { continue };
            pool.counter(stock.produced, stock.inventory);
        }
    }

    pub(crate) fn machine_issue(&mut self, center: &str, before: f64, qty: i64,
        ticket: Option<u64>) -> BTreeMap<String, i64> {
        let Some(pool) = self.machine_close.as_mut().and_then(|book| book.0.get_mut(center))
            else { return BTreeMap::new() };
        pool.issue(before, self.local[center].goods["machinery"].inventory, qty, ticket)
    }
}

#[test]
fn joint_machine_tickets_and_named_holds() {
    let mut book = MachineClose::default();
    book.output("counter", "A".into(), 7000);
    let pool = book.0.get_mut("counter").unwrap();
    pool.open(7000, 0, 3.);
    pool.counter(7., 10.);
    assert_eq!(pool.issue(10., 4., 6000, Some(1))["A"], 3000);
    assert_eq!(pool.issue(4., 0., 4000, Some(2))["A"], 1000);
    let (_, tickets, total, makers) = book.combined().next().unwrap();
    assert_eq!((tickets, total, makers["A"]), (vec![1, 2], 10000, 7000));

    for (maker, a) in [(Some("B"), 7000), (None, 5000)] {
        let mut book = MachineClose::default();
        book.output("counter", "A".into(), 7000);
        book.output("counter", "B".into(), 3000);
        book.hold("counter", maker, 2000);
        let pool = book.0.get_mut("counter").unwrap();
        pool.open(10000, 2000, 0.);
        pool.counter(10., 8.);
        assert_eq!(pool.total, Some(8000));
        let marks = pool.issue(8., 0., 8000, Some(1));
        assert_eq!((marks["A"], marks["B"]), (a, 1000));
    }
}
