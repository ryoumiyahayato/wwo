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
        let amounts = &mut self.0.entry(center.to_owned()).or_default().delivered;
        *amounts.entry(firm).or_default() += milli;
    }
}

impl MacroEconomy {
    // After factory inputs have been taken, before the market posts output.
    pub(crate) fn machine_opening(&mut self) {
        let Some(book) = &mut self.machine_close else { return };
        for (id, pool) in &mut book.0 {
            let Some(node) = self.local.get(id) else { continue };
            let Some(stock) = node.goods.get("machinery") else { continue };
            if node.named_origin_milli.get("machinery").copied().unwrap_or(0) != 0 { continue; }
            let actual = self.industrial_output_milli.get(id).and_then(|m| m.get("machinery")).copied();
            let sum = pool.delivered.values().try_fold(0_i64, |a, &n| a.checked_add(n));
            if sum.is_some() && sum == actual { pool.opening = upper(stock.inventory); }
        }
    }

    // Include all anonymous workshop output. Giving every withdrawal the
    // entire competing supply also covers all intervening consumption/loss.
    pub(crate) fn machine_counter(&mut self) {
        let Some(book) = &mut self.machine_close else { return };
        for (id, pool) in &mut book.0 {
            let Some(stock) = self.local.get(id).and_then(|m| m.goods.get("machinery")) else { continue };
            pool.total = pool.opening.and_then(|opening| {
                let named = pool.delivered.values().try_fold(0_i64, |a, &n| a.checked_add(n))?;
                let produced = upper(stock.produced)?;
                let total = opening.checked_add(produced)?;
                (produced >= named && total >= upper(stock.inventory)?).then_some(total)
            });
            pool.shelf = Some(stock.inventory);
        }
    }

    pub(crate) fn machine_issue(&mut self, center: &str, before: f64, qty: i64,
        ticket: Option<u64>) -> BTreeMap<String, i64> {
        let mut marks = BTreeMap::new();
        let Some(pool) = self.machine_close.as_mut().and_then(|book| book.0.get_mut(center)) else { return marks };
        let Some(total) = pool.total else { return marks };
        let after = self.local[center].goods["machinery"].inventory;
        if pool.shelf != Some(before) || after != before - qty as f64 / 1000. || qty > total {
            pool.total = None;
            return marks;
        }
        pool.shelf = Some(after);
        if let Some(id) = ticket {
            if qty <= 0 || qty > total - pool.withdrawn || pool.tickets.last().is_some_and(|&last| last >= id) {
                pool.total = None;
                return marks;
            }
            pool.withdrawn += qty;
            pool.tickets.push(id);
        }
        for (firm, &made) in &pool.delivered {
            // Never assign an uncertain remainder to another ticket.
            let used = pool.issued.entry(firm.clone()).or_default();
            let proven = (qty - (total - made)).min(made - *used);
            if proven > 0 {
                marks.insert(firm.clone(), proven);
                *used += proven;
            }
        }
        marks
    }
}
