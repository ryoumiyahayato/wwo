//! Unfilled routine machine parts live on the buyer's book for one close.
//! There is no payment, stock reservation or sale in this book.
use super::{Ledger, MAX_AMOUNT, MINUTES_PER_DAY};
use crate::formal_household::demand::precise_expense;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Parts {
    day: i64,
    sites: BTreeMap<String, Claim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forwarded: Option<(String, i64)>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    operator: String,
    owner: String,
    account: String,
    worked: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prior_posts: Option<u16>,
    requested: i64,
    delivered: i64,
    ticks: i64,
    room: i64,
    prior: i64,
    milli: i64,
}

fn affordable(max: i64, ticks: i64, room: i64) -> i64 {
    if ticks <= 0 || room <= 0 { return 0; }
    let (mut low, mut high) = (0, max.min(1_000_000_000));
    while low < high {
        let trial = low + (high - low + 1) / 2;
        if precise_expense(trial as u64, ticks as u64) <= room as u64 {
            low = trial;
        } else {
            high = trial - 1;
        }
    }
    low
}

impl Claim {
    fn valid(&self) -> bool {
        let prior = i64::from(self.prior_posts.unwrap_or(0));
        self.worked > 0 && prior < 350 && self.requested <= self.worked.saturating_add(prior) / 350
            && (0..self.requested).contains(&self.delivered)
            && (1..=MAX_AMOUNT).contains(&self.room)
            && (0..=MAX_AMOUNT - self.room).contains(&self.prior)
            && self.milli > 0
            && affordable(self.requested - self.delivered, self.ticks, self.room) == self.milli
    }
}

impl Parts {
    // Called only for the unfilled physical item after the steel allocation.
    // A partial checkout has already withdrawn the delivered parts.
    pub(super) fn record(slot: &mut Option<Box<Self>>, day: i64, firm: &str,
        operator: &str, owner: &str, account: &str, worked: i64, prior_posts: Option<u16>, requested: i64,
        missing: i64, ticks: i64, room: i64, prior: i64) -> i64 {
        if day <= 0 || !(1..=requested).contains(&missing) { return 0; }
        let milli = affordable(missing, ticks, room);
        let claim = Claim { operator: operator.into(), owner: owner.into(), account: account.into(),
            worked, prior_posts, requested, delivered: requested - missing, ticks, room, prior, milli };
        if !claim.valid() { return 0; }
        let book = slot.get_or_insert_with(|| Box::new(Self {
            day, sites: BTreeMap::new(), forwarded: None,
        }));
        if book.day != day || book.sites.contains_key(firm) || book.forwarded.is_some() { return 0; }
        book.sites.insert(firm.into(), claim);
        milli
    }

    pub(crate) fn valid(&self, day: i64, buyer: &str,
        mut legal: impl FnMut(&str, &str, &str, &str, i64, Option<u16>) -> bool,
        seller: impl FnOnce(&str) -> bool) -> bool {
        if day <= 0 || self.day != day || self.sites.is_empty() { return false; }
        let mut total = 0i64;
        let mut room = MAX_AMOUNT;
        for (firm, row) in &self.sites {
            if !row.valid() || !legal(firm, &row.operator, &row.owner, &row.account, row.worked, row.prior_posts) {
                return false;
            }
            let bill = precise_expense(row.milli as u64, row.ticks as u64);
            if bill > room as u64 { return false; }
            room -= bill as i64;
            let Some(sum) = total.checked_add(row.milli) else { return false };
            total = sum;
        }
        self.forwarded.as_ref().is_none_or(|(source, milli)| source != buyer
            && (1..=total).contains(milli) && seller(source))
    }

    // One accepted alternative per destination. Ordinary equipment demand
    // has first use of a mixed quote. Only complete thousandths can transfer.
    pub(crate) fn forward(&mut self, source: &str, units: f64, ordinary_gap: f64) -> f64 {
        if self.forwarded.is_some() || !units.is_finite() || !ordinary_gap.is_finite() {
            return 0.;
        }
        let net = ((units - ordinary_gap.max(0.)) * 1000. + 1e-9).floor() as i64;
        let total = self.sites.values().fold(0i64, |sum, row| sum.saturating_add(row.milli));
        let milli = net.min(total);
        if milli <= 0 { return 0.; }
        self.forwarded = Some((source.into(), milli));
        milli as f64 / 1000.
    }

    pub(crate) fn forwarded(&self) -> Option<(&str, i64)> {
        self.forwarded.as_ref().map(|(id, milli)| (id.as_str(), *milli))
    }

    // Read the new day's actual site allowance after open_factory_day.
    // Renewed grants and an acquirer's wallet cannot back the old ticket.
    pub(crate) fn eligible(&self, day: i64, ledger: &Ledger, ticks: i64, mut receipts: i64,
        mut active: impl FnMut(&str, &str, &str) -> bool) -> i64 {
        if day.checked_sub(1) != Some(self.day) || ticks <= 0 { return 0; }
        let Some(minute) = day.checked_mul(MINUTES_PER_DAY) else { return 0 };
        let mut total = 0i64;
        for (firm, row) in &self.sites {
            if receipts <= 0 { break; }
            if !active(firm, &row.operator, &row.owner)
                || !ledger.default_account(&row.owner).is_some_and(|a| a.account_id == row.account) {
                continue;
            }
            let room = ledger.factory_limit(&row.account, firm, minute)
                .saturating_sub(row.prior).min(row.room).min(receipts);
            let milli = affordable(row.milli, ticks, room);
            receipts -= precise_expense(milli as u64, ticks as u64) as i64;
            total = total.saturating_add(milli);
        }
        total
    }
}
