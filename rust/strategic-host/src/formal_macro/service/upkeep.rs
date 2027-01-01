//! One closing session. A failed four-item overhaul leaves every unpaid
//! item on the shelf. Net the shelf once at wholesale, after joining carts.
use super::{Ledger, MacroEconomy, MAX_AMOUNT, MINUTES_PER_DAY};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Carts {
    // Before scarce steel divides routine work and complete overhauls.
    split: BTreeMap<String, (i64, i64)>,
    by_site: BTreeMap<String, Cart>,
}

struct Cart {
    center: String,
    operator: String,
    owner: String,
    account: String,
    lines: i64,
    room: i64,
}

// Only the unpaid part survives this close. The material bill is derived
// from line count and the common four-item recipe, never from free quantities.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpkeepSession {
    day: i64,
    sites: BTreeMap<String, Indication>,
    forwarded: BTreeMap<String, f64>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Indication {
    operator: String,
    owner: String,
    account: String,
    lines: i64,
    bill: i64,
    room: i64,
    ticks: [i64; 4],
}

fn invoice(lines: i64, kit: [(&str, i64); 4], ticks: [i64; 4]) -> Option<i64> {
    let mut bill = 0i64;
    for ((_, per), price) in kit.into_iter().zip(ticks) {
        let milli = lines.checked_mul(per)?;
        if !(1..=1_000_000_000).contains(&milli) || price <= 0 { return None; }
        let cost = crate::formal_household::demand::precise_expense(milli as u64, u64::try_from(price).ok()?);
        if cost == 0 || cost > (MAX_AMOUNT - bill) as u64 { return None; }
        bill += cost as i64;
    }
    Some(bill)
}

impl UpkeepSession {
    pub(super) fn total_bill(&self) -> i64 {
        self.sites.values().map(|site| site.bill).sum()
    }

    pub(super) fn site_bill(&self, firm: &str) -> i64 {
        self.sites.get(firm).map_or(0, |row| row.bill)
    }

    pub(crate) fn valid(&self, day: i64, kit: [(&str, i64); 4],
        mut legal: impl FnMut(&str, &str, &str, &str, i64) -> bool) -> bool {
        if day <= 0 || day != self.day || self.sites.is_empty() { return false; }
        let mut lines = 0i64;
        let mut room = MAX_AMOUNT;
        for (firm, row) in &self.sites {
            if row.lines <= 0 || row.bill > room || row.bill > row.room || row.room > MAX_AMOUNT
                || invoice(row.lines, kit, row.ticks) != Some(row.bill)
                || !legal(firm, &row.operator, &row.owner, &row.account, row.lines) { return false; }
            room -= row.bill;
            let Some(n) = lines.checked_add(row.lines) else { return false };
            lines = n;
        }
        self.forwarded.iter().all(|(good, &units)| units.is_finite() && units > 0.
            && kit.iter().any(|&(id, per)| id == good && units <= lines as f64 * per as f64 / 1000. + 1e-9))
    }

    // Assign each non-binding export inquiry to at most the remaining cart
    // volume. Inbound cargo is accounted separately on the next morning.
    pub(crate) fn forward(&mut self, good: &str, units: f64, gross: f64) {
        let placed = self.forwarded.get(good).copied().unwrap_or_default();
        if units > 0. && gross > placed {
            self.forwarded.insert(good.into(), gross.min(placed + units));
        }
    }

    // Only the still-authorized operator may carry an indication to the
    // next shift. The ledger day must match the site's funding cycle.
    pub(crate) fn eligible_lines(&self, day: i64, ledger: &Ledger,
        mut eligible: impl FnMut(&str, &str, &str, &str, i64) -> bool) -> i64 {
        if day.checked_sub(1) != Some(self.day) { return 0; }
        self.sites.iter().filter_map(|(firm, row)| {
            if !eligible(firm, &row.operator, &row.owner, &row.account, row.lines)
                || ledger.default_account(&row.owner)?.account_id != row.account
                || ledger.factory_limit(&row.account, firm, self.day * MINUTES_PER_DAY) < row.bill {
                return None;
            }
            Some(row.lines)
        }).sum()
    }
}

impl MacroEconomy {
    // Consume the entire one-day book, including stale or ineligible sites.
    // Arrivals already on the shelf are deducted by commissioning_shortfall.
    pub(crate) fn offer_upkeep_work(&mut self, center: &str, lines: i64,
        kit: [(&str, i64); 4], inbound: &BTreeMap<(String, String), f64>) {
        let Some(session) = self.local.get_mut(center).and_then(|n| n.upkeep.take()) else { return };
        if lines <= 0 { return; }
        for (good, per) in kit {
            let forwarded = session.forwarded.get(good).copied().unwrap_or_default();
            let due = inbound.get(&(center.to_owned(), good.to_owned())).copied().unwrap_or_default();
            let pending = (lines as f64 * per as f64 / 1000. - forwarded - due).max(0.);
            if pending > 0. {
                self.industrial_orders.entry(center.into()).or_default()
                    .entry(good.into()).or_default().pending_assets = pending;
            }
        }
    }

    pub(crate) fn mark_upkeep_split(&mut self, firm: &str, lines: i64, grant: i64) {
        if let Some(r) = self.repairs.as_mut().filter(|r| !r.settled) {
            r.upkeep.split.entry(firm.into()).or_insert((lines, grant));
        }
    }

    // One line was repaired under a separate paid mill order, outside
    // the four-good checkout. Only the residual split may be carried.
    pub(crate) fn apply_alloy_repair(&mut self, firm: &str, spent: i64) {
        if let Some((lines, room)) = self.repairs.as_mut().filter(|r| !r.settled)
            .and_then(|r| r.upkeep.split.get_mut(firm)) {
            *lines -= 1;
            *room = room.saturating_sub(spent).max(0);
        }
    }

    // Called once after checkout. A split may have paid zero, some, or
    // all locally feasible lines. Never pair that bill with another kit.
    pub(crate) fn record_upkeep_cart(&mut self, ledger: &Ledger, minute: i64,
        center: &str, operator: &str, owner: &str, firm: &str, missing_lines: i64, grant: i64,
        paid_lines: i64, paid_centimes: i64) {
        let day = minute / MINUTES_PER_DAY;
        let Some(r) = self.repairs.as_mut().filter(|r| !r.settled && r.day == day) else { return };
        let (lines, room) = r.upkeep.split.remove(firm)
            .unwrap_or((missing_lines, grant));
        if paid_lines < 0 || paid_centimes < 0 || (paid_lines > 0) != (paid_centimes > 0)
            || paid_lines >= lines || paid_centimes >= room
            || ledger.has_payment_batch(&format!("upkeep:{firm}:{day}")) != (paid_lines > 0) {
            return;
        }
        let Some(balance) = ledger.default_account(owner) else { return };
        r.upkeep.by_site.entry(firm.into()).or_insert_with(|| Cart {
            center: center.into(), operator: operator.into(), owner: owner.into(), account: balance.account_id.into(),
            lines: lines - paid_lines, room: room - paid_centimes,
        });
    }

    // Run before publish_service_requests consumes routine limits. These
    // quantities carry no title or payment and do not enter daily turnover.
    pub(crate) fn funded_upkeep(&mut self, ledger: &Ledger, minute: i64,
        kit: [(&str, i64); 4]) -> BTreeMap<String, BTreeMap<String, f64>> {
        let day = minute / MINUTES_PER_DAY;
        let mut result = BTreeMap::<String, BTreeMap<String, f64>>::new();
        let Some(r) = self.repairs.as_mut().filter(|r| !r.settled && r.day == day) else { return result };
        let carts = std::mem::take(&mut r.upkeep);
        let mut receipts = BTreeMap::new();
        for (firm, cart) in carts.by_site {
            let Some(node) = self.local.get_mut(&cart.center) else { continue };
            let Some(b) = ledger.default_account(&cart.owner) else { continue };
            if b.account_id != cart.account { continue; }
            // Site allowances already exclude other plants' grants, wages
            // and cleared proceeds. Only this site's routine bid can overlap.
            let routine = self.service_requests.get(&format!("facility-service:{firm}:{day}"))
                .map_or(0, |q| q.limit.max(0));
            let site = ledger.factory_limit(b.account_id, &firm, minute);
            let seller = receipts.entry(cart.center.clone()).or_insert(MAX_AMOUNT - node.receipts_due);
            let room = cart.room.min(site.saturating_sub(routine)).min(*seller);
            let ticks = kit.map(|(id, _)| node.goods[id].ask_ticks());
            let Some(bill) = invoice(cart.lines, kit, ticks).filter(|&cost| cost <= room) else { continue };
            let session = node.upkeep.get_or_insert_with(|| Box::new(UpkeepSession {
                day, sites: BTreeMap::new(), forwarded: BTreeMap::new(),
            }));
            if session.day != day || session.sites.contains_key(&firm) { continue; }
            session.sites.insert(firm, Indication { operator: cart.operator, owner: cart.owner,
                account: cart.account, lines: cart.lines, bill, room, ticks });
            *seller -= bill;
            let rows = result.entry(cart.center).or_default();
            for (good, per) in kit {
                *rows.entry(good.into()).or_default() += (cart.lines * per) as f64 / 1000.;
            }
        }
        result
    }
}
