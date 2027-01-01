//! A second destination on the original Nanterre appropriation. No second
//! treasury, grant, workshop, kiln, or unassigned stock. Every ticket binds
//! the site at purchase, before the first heating or carriage.
use super::{CarbonBook, Job, Ledger, Posting, Retention, TERM};
use crate::formal_macro::paris_lighting::{batignolles, CENTER};
use serde::{Deserialize, Serialize};

const TICKETS: usize = 4 + batignolles::SERVICES;
const WORKS: &str = "nanterre:batignolles:";
const POWER: &str = "square-batignolles:power:";

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SquareLots {
    pub(crate) lot: Vec<Posting>,
    pub(crate) prior: Vec<Posting>,
}

pub(crate) fn key(job: Job, day: i64) -> String {
    let prefix = if job == Job::Light { POWER } else { WORKS };
    format!("{prefix}{day}")
}

/// Start a new quote pass only after definite workshop purchases. A
/// delivery must still reserve its original treasury account. This pool
/// only prevents quoting the same funds, seller headroom or wage room
/// twice while neither order is reserved.
#[derive(Clone, Copy)]
pub(crate) struct PublicRoom {
    pub(crate) cash: i64,
    pub(crate) sales: i64,
    pub(crate) wages: i64,
}

impl PublicRoom {
    pub(crate) fn open(city: &CarbonBook, ledger: &Ledger, market: &str, day: i64,
        discretionary: i64, receipt_room: i64) -> Option<Self> {
        if !city.permits_carbon() { return None; }
        let account = ledger.default_account(&city.owner)?;
        if account.account_id != format!("account:treasury:{}", city.owner) { return None; }
        let worker = ledger.opening_class_account(CENTER, 0).ok()?;
        let seller = Ledger::market_account_id(market);
        let room = Self {
            cash: city.available(day).min(account.available).min(discretionary),
            sales: receipt_room.min(ledger.room_for_receipt(&seller).unwrap_or(super::MAX_AMOUNT)),
            wages: ledger.room_for_receipt(&worker).unwrap_or(0),
        };
        (room.cash > 0 && room.sales > 0 && room.wages > 0).then_some(room)
    }

    pub(crate) fn after(self, power: i64, wage: i64) -> Option<Self> {
        let raw = power.checked_add(wage)?;
        if power <= 0 || wage <= 0 || raw > self.cash || power > self.sales || wage > self.wages {
            return None;
        }
        Some(Self { cash: self.cash - raw, sales: self.sales - power, wages: self.wages - wage })
    }
}

/// Each active lot occupies the workshop through its dated carriage.
/// An unfinished lot keeps the slot even on a stalled or cooling day.
fn occupied(rows: &[Posting], day: i64) -> bool {
    rows.first().is_some_and(|first| first.day <= day && rows.get(3).is_none_or(|p| p.day >= day))
}

impl SquareLots {
    fn rows(&self) -> impl Iterator<Item = &Posting> { self.prior.iter().chain(&self.lot) }

    pub(crate) fn spent_since(&self, start: i64) -> i64 {
        self.rows().filter(|p| p.day >= start).fold(0_i64, |v,p| v.saturating_add(p.cost()))
    }

    pub(crate) fn blocks_avenue(&self, day: i64) -> bool { occupied(&self.lot, day) }

    /// Call with the single remaining grant after all earlier definite
    /// purchases. A lighting request still needs its own paid roster.
    pub(crate) fn next(&self, city: &CarbonBook, day: i64) -> Option<Job> {
        if !city.permits_carbon() || city.available(day) <= 0 || self.lot.last().is_some_and(|p| p.day >= day) {
            return None;
        }
        match self.lot.len() {
            n if (4..TICKETS).contains(&n) => batignolles::dark_request(day).then_some(Job::Light),
            _ if occupied(&city.lot, day) => None,
            0 | TICKETS => Some(Job::Mix),
            1 => Some(Job::Fire),
            2 => (day - self.lot[1].day >= 2).then_some(Job::Refire),
            3 => Some(Job::Carry),
            _ => None,
        }
    }

    /// Only after the original wage/material or wage/energy payment.
    pub(crate) fn post(&mut self, row: Posting) {
        if row.job == Job::Mix && self.lot.len() == TICKETS {
            self.prior.append(&mut self.lot);
        }
        self.lot.push(row);
    }

    pub(crate) fn retain(&self, live: &mut Retention) {
        live.ids.extend(self.rows().map(|p| format!("{}:pay", key(p.job, p.day))));
    }

    pub(crate) fn attached(ledger: &Ledger, city: Option<&CarbonBook>, square: Option<&Self>) -> bool {
        let account = format!("cohort:producers:{CENTER}:0");
        ledger.personal_receipts(&account).filter(|r| r.incoming && r.id.ends_with(":pay")
            && (r.id.starts_with(WORKS) || r.id.starts_with(POWER))).all(|r| {
            let (Some(city), Some(square)) = (city, square) else { return false };
            let Some(first) = square.lot.first() else { return false };
            let day = r.minute / 1440;
            day < first.day.min(city.opened) || square.rows().any(|p|
                p.day == day && r.id == format!("{}:pay", key(p.job, day)))
        })
    }

    /// Used after the avenue's own row and payer checks. Cross-check the
    /// fabrication intervals as well as the two sites' aggregate spending.
    pub(crate) fn valid(&self, city: &CarbonBook, ledger: &Ledger, market: &str, day: i64) -> bool {
        if self.lot.is_empty() || self.lot.len() > TICKETS || self.prior.len() % TICKETS != 0
            || self.prior.len() > 2 * TICKETS || city.available(city.opened) < 0 {
            return false;
        }
        let payer = format!("account:treasury:{}", city.owner);
        let seller = Ledger::market_account_id(market);
        let Ok(worker) = ledger.opening_class_account(CENTER, 0) else { return false };
        let mut last = 0;
        for batch in self.prior.chunks(TICKETS).chain(std::iter::once(self.lot.as_slice())) {
            if city.prior.chunks(4 + super::SERVICES).chain(std::iter::once(city.lot.as_slice()))
                .any(|other| occupied(other, batch[0].day)
                    || other.first().is_some_and(|p| occupied(batch, p.day))) {
                return false;
            }
            for (index, row) in batch.iter().enumerate() {
                let job = [Job::Mix, Job::Fire, Job::Refire, Job::Carry]
                    .get(index).copied().unwrap_or(Job::Light);
                if row.job != job || row.day <= last || row.day > day || row.day - city.opened >= TERM
                    || index == 2 && row.day - last < 2 || row.goods.len() != job.inputs().len()
                    || job == Job::Light && (!batignolles::dark_request(row.day) || row.power <= 0)
                    || job != Job::Light && row.power != 0 { return false; }
                let id = key(job, row.day);
                let paid = |part: &str, to: &str, value: i64, kind: &str, what: &str| {
                    let ticket = format!("{id}:{part}");
                    value > 0 && ledger.has_payment(&ticket, &payer, to, value, kind, what)
                        && ledger.payment_minute(&ticket) == row.day.checked_mul(1440)
                };
                // Both wage and goods legs keep their distinct IDs when a
                // four-leg joint order commits under the avenue's batch ID.
                let mut expected = vec![format!("{id}:pay")];
                expected.extend(job.inputs().iter().map(|(good, _)| format!("{id}:{good}")));
                if job == Job::Light { expected.push(format!("{id}:delivery")); }
                let mut batch_id = id.clone();
                if job == Job::Light && !ledger.has_payment_batch(&id) {
                    batch_id = job.key(row.day);
                    let bill = format!("{batch_id}:delivery");
                    let labor = format!("{batch_id}:pay");
                    let Some(first) = ledger.payment(&bill) else { return false };
                    if first.amount != row.power && first.amount != row.power.saturating_add(1)
                        || first.minute != row.day * 1440
                        || !ledger.has_payment(&bill, &payer, &seller, first.amount, "goods", "electricity_service")
                        || !ledger.has_payment(&labor, &payer, &worker, row.wage, "wage", CENTER) {
                        return false;
                    }
                    expected.extend([bill, labor]);
                }
                let batch = ledger.payment_batch_ids(&batch_id).is_some_and(|ids|
                    ids.len() == expected.len() && expected.iter().all(|want|
                        ids.iter().any(|item| item.as_str() == Some(want.as_str()))));
                if !batch || !paid("pay", &worker, row.wage, "wage", CENTER)
                    || !job.inputs().iter().zip(&row.goods).all(|(&(good, _), &price)|
                        paid(good, &seller, price, "goods", good))
                    || job == Job::Light && !paid("delivery", &seller, row.power, "goods", "electricity_service") {
                    return false;
                }
                last = row.day;
            }
            if batch.len() >= 4 && batignolles::remaining_pairs(batch.len() - 4).is_none() {
                return false;
            }
        }
        true
    }
}
