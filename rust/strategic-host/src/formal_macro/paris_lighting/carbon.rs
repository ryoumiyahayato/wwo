//! One paid lot, from the Nanterre works to the Avenue de Clichy lamps.
//! The four successive jobs have separate dated receipts. No saleable
//! secondary output, no simultaneous second kiln job, no fungible balance.
use crate::formal_ledger::{Ledger, MAX_AMOUNT, Retention};
use serde::{Deserialize, Serialize};
pub(crate) mod square;
pub(crate) mod inquiry;
pub(crate) mod halles;

pub(crate) const PARIS: u16 = 297; // arrondissement 751
pub(crate) const NANTERRE: u16 = 298; // Saint-Denis (752), Puteaux canton
pub(crate) const PLANT: &str = "Compagnie française de charbons pour l’électricité, Moulin Noir, Nanterre";
pub(crate) const PARIS_POOL: &str = "administrative_region:france_arrondissement_751";
pub(crate) const WORKS_POOL: &str = "administrative_region:france_arrondissement_752";
const TERM: i64 = 28;
// Model 24 pairs of 12-inch rods. In units of 1/60 mm, 50 minutes
// consumes 1270 positive and 635 negative. Keep both stubs out of trade.
const LENGTH: u32 = 3048 * 6;
const GRIP: u32 = 508 * 6;
const WEAR: [u32; 2] = [1270, 635];
const SERVICES: usize = ((LENGTH - GRIP) / WEAR[0]) as usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub(crate) enum Job { Mix, Fire, Refire, Carry, Light }

impl Job {
    pub(crate) fn inputs(self) -> &'static [(&'static str, i64)] {
        match self {
            // Coal: 38 kg for 1.5 kg tar and 4.5 kg coke dust, plus 3 kg
            // for the steam drive. Purchased coke heats the retort and kiln.
            Self::Mix => &[("coal", 41), ("coke", 6)],
            Self::Fire | Self::Refire => &[("coke", 6)],
            Self::Carry | Self::Light => &[],
        }
    }

    pub(crate) fn hours(self) -> u32 {
        match self {
            Self::Mix => 2,
            Self::Fire | Self::Refire => 3 * 8,
            Self::Carry => 6,
            Self::Light => 3,
        }
    }

    pub(crate) fn staff(self) -> i64 { i64::from(self.hours().div_ceil(8)) }
    pub(crate) fn pool(self) -> &'static str {
        if self == Self::Light { PARIS_POOL } else { WORKS_POOL }
    }
    pub(crate) fn district(self) -> u16 {
        if self == Self::Light { PARIS } else { NANTERRE }
    }
    pub(crate) fn key(self, day: i64) -> String {
        if self == Self::Light { format!("avenue-clichy:power:{day}") }
        else { format!("nanterre:carbon:{day}") }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Posting {
    pub day: i64,
    pub job: Job,
    pub wage: i64,
    pub goods: Vec<i64>,
    pub power: i64,
}

impl Posting {
    pub(crate) fn cost(&self) -> i64 {
        self.goods.iter().fold(self.wage.saturating_add(self.power), |n, &q| n.saturating_add(q))
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Grant {
    Both,
    Local { coal: i64, wage: i64 },
    Interrupted { day: i64 },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CarbonBook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<Grant>,
    // Only the joint municipal grants opened from V95 onward.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) halles: Option<Box<halles::Register>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) square: Option<Box<square::SquareLots>>,
    pub owner: String,
    pub opened: i64,
    pub appropriation: i64,
    pub revoked: bool,
    pub lot: Vec<Posting>,
    // Keep consumed lots through this review so a second order cannot
    // spend the same appropriation. The live lot survives renewal.
    pub prior: Vec<Posting>,
}

impl CarbonBook {
    pub(crate) fn permits_carbon(&self) -> bool {
        !self.revoked && matches!(self.scope, None | Some(Grant::Both))
    }

    pub(crate) fn authorize(&mut self, owner: &str, day: i64, grant: i64) {
        if self.owner == owner && day.saturating_sub(self.opened) >= TERM {
            self.opened = day;
            self.appropriation = grant;
            self.revoked = false;
            self.prior.clear();
            if let Some(square) = &mut self.square { square.prior.clear(); }
        }
    }

    pub(crate) fn available(&self, day: i64) -> i64 {
        if !(0..TERM).contains(&day.saturating_sub(self.opened)) { return 0; }
        self.prior.iter().chain(&self.lot).filter(|p| p.day >= self.opened)
            .fold(self.appropriation, |n, p| n.saturating_sub(p.cost()))
            .saturating_sub(self.square.as_ref().map_or(0, |s| s.spent_since(self.opened)))
            .saturating_sub(self.halles.as_ref().map_or(0, |h| h.spent_since(self.opened)))
    }

    pub(crate) fn spent(&self) -> bool { self.lot.len() >= 4 + SERVICES }

    pub(crate) fn remaining(&self) -> [u32; 2] {
        if self.lot.len() < 4 { return [0; 2]; }
        WEAR.map(|n| LENGTH.saturating_sub(n.saturating_mul((self.lot.len() - 4) as u32)))
    }

    pub(crate) fn next(&self, day: i64) -> Option<Job> {
        if !self.permits_carbon() || self.available(day) <= 0 || self.lot.last().is_some_and(|p| day <= p.day) { return None; }
        match self.lot.len() {
            n if !(4..4 + SERVICES).contains(&n)
                && self.square.as_ref().is_some_and(|s| s.blocks_avenue(day)) => None,
            0 => Some(Job::Mix),
            1 => Some(Job::Fire),
            2 => (day - self.lot[1].day >= 2).then_some(Job::Refire), // cooling
            3 => Some(Job::Carry),
            n if n < 4 + SERVICES => Some(Job::Light),
            _ => Some(Job::Mix),
        }
    }

    pub(crate) fn post(&mut self, row: Posting) {
        if row.job == Job::Mix && !self.lot.is_empty() {
            self.prior.append(&mut self.lot);
        }
        self.lot.push(row);
    }

    pub(crate) fn retain(&self, live: &mut Retention) {
        if let Some(h) = &self.halles { h.retain(live); }
        if let Some(square) = self.square.as_ref() { square.retain(live); }
        for p in self.prior.iter().chain(&self.lot) {
            live.ids.insert(format!("{}:pay", p.job.key(p.day)));
        }
    }

    // Check the reverse link too. Removing the book or its most recent
    // delivery must not restore unused rods or reset this term's allowance.
    // Older spent lots cease to be live when the next grant is authorized.
    pub(crate) fn attached(ledger: &Ledger, book: Option<&Self>) -> bool {
        if !halles::Register::attached(ledger, book.and_then(|b| b.halles.as_deref())) {
            return false;
        }
        if !square::SquareLots::attached(ledger, book, book.and_then(|b| b.square.as_deref())) {
            return false;
        }
        let owner = format!("cohort:producers:{}:0", super::CENTER);
        ledger.personal_receipts(&owner).filter(|r| r.incoming && r.id.ends_with(":pay")
            && (r.id.starts_with("nanterre:carbon:") || r.id.starts_with("avenue-clichy:power:")))
            .all(|r| {
                let Some(book) = book else { return false };
                let Some(first) = book.lot.first() else { return false };
                let day = r.minute / 1440;
                day < first.day.min(book.opened) || book.prior.iter().chain(&book.lot)
                    .any(|p| p.day == day && r.id == format!("{}:pay", p.job.key(day)))
            })
    }

    pub(crate) fn valid(&self, ledger: &Ledger, market: &str, day: i64) -> bool {
        let payer = format!("account:treasury:{}", self.owner);
        if self.opened <= 0 || self.opened > day || !(1..=MAX_AMOUNT).contains(&self.appropriation)
            || self.prior.len() % (4 + SERVICES) != 0 || self.prior.len() > 2 * (4 + SERVICES)
            || self.prior.last().is_some_and(|p| self.lot.first().is_none_or(|r| r.day <= p.day))
            || self.available(self.opened) < 0 || self.lot.len() > 4 + SERVICES
            || ledger.default_account(&self.owner).is_none_or(|a| a.account_id != payer) { return false; }
        if self.square.as_ref().is_some_and(|s| !s.valid(self, ledger, market, day)) { return false; }
        if self.halles.as_ref().is_some_and(|h| !h.valid(self, ledger, market, day)) { return false; }
        let suspended = match self.scope {
            Some(Grant::Local { coal, wage }) => {
                if !(1..=MAX_AMOUNT).contains(&coal) || !(1..=MAX_AMOUNT).contains(&wage)
                    || self.appropriation > halles::local_limit(self.halles.as_deref(), self.opened, coal, wage)
                    { return false; }
                Some(self.opened)
            }
            Some(Grant::Interrupted { day: stop }) => {
                if stop < self.opened || stop > day || stop - self.opened >= TERM { return false; }
                Some(stop)
            }
            _ => None,
        };
        if suspended.is_some_and(|stop| self.prior.iter().chain(&self.lot).any(|p| p.day >= stop)
            || self.square.as_ref().is_some_and(|s| s.spent_since(stop) > 0)) { return false; }
        if self.lot.is_empty() { return self.prior.is_empty() && self.square.is_none(); }
        let Ok(worker) = ledger.opening_class_account(super::CENTER, 0) else { return false };
        let seller = Ledger::market_account_id(market);
        let mut last_day = 0;
        self.prior.iter().chain(&self.lot).enumerate().all(|(index,p)| {
            let i = index % (4 + SERVICES);
            let expected = [Job::Mix, Job::Fire, Job::Refire, Job::Carry].get(i).copied().unwrap_or(Job::Light);
            if p.job != expected || p.day <= 0 || p.day > day || p.wage <= 0
                || p.goods.len() != expected.inputs().len()
                || p.day <= last_day || i == 2 && p.day - last_day < 2
                || (p.day >= self.opened && p.day - self.opened >= TERM)
                || (if expected == Job::Light { p.power <= 0 } else { p.power != 0 }) { return false; }
            last_day = p.day;
            let key = expected.key(p.day);
            let paid = |suffix: &str, to: &str, value: i64, kind: &str, what: &str| {
                let id = format!("{key}:{suffix}");
                value > 0 && ledger.has_payment(&id, &payer, to, value, kind, what)
                    && ledger.payment_minute(&id) == p.day.checked_mul(1440)
            };
            ledger.has_payment_batch(&key) && paid("pay", &worker, p.wage, "wage", super::CENTER)
                && expected.inputs().iter().zip(&p.goods).all(|(&(good,_), &price)|
                    paid(good, &seller, price, "goods", good))
                && (p.power == 0 || paid("delivery", &seller, p.power, "goods", "electricity_service"))
        })
    }
}
