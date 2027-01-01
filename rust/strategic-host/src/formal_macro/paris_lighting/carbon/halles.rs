//! Municipal cellar circuit, Pavillon de la Boucherie, Rambuteau / Vauvilliers.
//! G. Claude, La Lumière électrique 53 (1894), pp. 53–56. One daytime
//! Lecouteux-Garnier group drives a pair of 150 V, 250 A Desroziers.
//! No credit for battery discharge, night Edison sets or high tension sales.
use super::{CarbonBook, Ledger, Retention, TERM};
use serde::{Deserialize, Serialize};

pub(crate) const HOURS: i64 = 8;
pub(crate) const CREW: i64 = 9;
pub(crate) const LAMPS: i64 = 500;
// Lower installed count, 16 candles at the comparison's 3.5 W/candle.
// The remaining station and auxiliary load is a residual, never sold.
pub(crate) const CELLAR_KWH: i64 = LAMPS * 16 * 35 * HOURS / 10_000;
pub(crate) const GROSS_KWH: i64 = 40 * HOURS;
pub(crate) const COAL_KG: i64 = GROSS_KWH * 45 / 10;
// Prior age unknown. No credit for new bulbs at opening or at renewal.
const WATCHES: usize = (700 / HOURS) as usize;

#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Register {
    pub rows: Vec<Watch>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Watch {
    pub grant: i64,
    pub day: i64,
    pub turns: i64,
    pub wage: i64,
    pub coal: i64,
}

impl Watch {
    pub(crate) fn key(&self) -> String {
        format!("halles:cellar:{}:{}:{}", self.grant, self.day, self.turns)
    }
}

impl Register {
    pub(crate) fn ready(&self, day: i64) -> bool {
        self.rows.len() < WATCHES && self.rows.last().is_none_or(|p| p.day < day)
    }

    pub(super) fn spent_since(&self, opened: i64) -> i64 {
        self.rows.iter().rev().take_while(|p| p.day >= opened)
            .fold(0_i64, |n,p| n.saturating_add(p.coal).saturating_add(p.wage))
    }

    pub(super) fn retain(&self, live: &mut Retention) {
        for p in &self.rows { live.ids.insert(format!("{}:pay", p.key())); }
    }

    pub(super) fn attached(ledger: &Ledger, book: Option<&Self>) -> bool {
        let owner = format!("cohort:producers:{}:0", super::super::CENTER);
        ledger.personal_receipts(&owner).filter(|r| r.incoming
            && r.id.starts_with("halles:cellar:") && r.id.ends_with(":pay"))
            .all(|r| book.is_some_and(|h| h.rows.iter().any(|p| r.id == format!("{}:pay", p.key()))))
    }

    pub(super) fn valid(&self, city: &CarbonBook, ledger: &Ledger, market: &str, day: i64) -> bool {
        let center = super::super::CENTER;
        let Ok(worker) = ledger.opening_class_account(center, 0) else { return false };
        let seller = Ledger::market_account_id(market);
        let payer = format!("account:treasury:{}", city.owner);
        let mut last = 0;
        let mut grant = 0;
        self.rows.len() <= WATCHES && self.rows.iter().all(|p| {
            if p.day <= last || p.day > day || p.grant <= 0 || p.grant > city.opened
                || !(1..TERM).contains(&(p.day - p.grant))
                || p.grant != city.opened && city.opened - p.grant < TERM
                || grant > 0 && grant != p.grant && p.grant - grant < TERM
                || !(1..=2).contains(&p.turns) || p.wage <= 0 || p.coal <= 0 { return false; }
            last = p.day;
            grant = p.grant;
            let id = p.key();
            let pay = format!("{id}:pay");
            let coal = format!("{id}:coal");
            ledger.has_payment_batch(&id)
                && ledger.has_payment(&pay, &payer, &worker, p.wage, "wage", center)
                && ledger.has_payment(&coal, &payer, &seller, p.coal, "goods", "coal")
                && ledger.payment_minute(&pay) == p.day.checked_mul(1440)
                && ledger.payment_minute(&coal) == p.day.checked_mul(1440)
        })
    }
}
