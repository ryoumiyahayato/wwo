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

// No retroactive watch on the review day. Replaying a live term uses
// the prior paid watches only, never today's price or current inventory.
pub(crate) fn local_limit(book: Option<&Register>, opened: i64, coal: i64, wage: i64) -> i64 {
    let used = book.map_or(0, |h| h.rows.iter().take_while(|p| p.day < opened).count());
    let count = (WATCHES.saturating_sub(used) as i64).min(TERM - 1);
    count.saturating_mul(coal.saturating_add(wage))
}

// Claude, p. 53: about 70 sixteen-candle lamps permanently draw over
// 4 kW. The 120 kWh daily figure includes fans; no hourly fan curve.
pub(crate) const STATION_FLOOR_KWH: i64 = 4 * HOURS;
pub(crate) const UNASSIGNED_KWH: i64 = GROSS_KWH - CELLAR_KWH - STATION_FLOOR_KWH;

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Ran, NoGrant, Revoked, BeforeGrant, Expired, Exhausted, AlreadyRan,
    Jurisdiction, Budget, Cash, Stoppage, Crew, Hours, Coal, Settlement,
}

impl Outcome {
    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::Ran => "已按原票供灯",
            Self::NoGrant => "未获市政照明授权",
            Self::Revoked => "授权已停",
            Self::BeforeGrant => "本班早于授权",
            Self::Expired => "授权已到期",
            Self::Exhausted => "余灯时不足整班",
            Self::AlreadyRan => "当班已记账",
            Self::Jurisdiction => "属地或付款主体不符",
            Self::Budget => "扣除弧灯承诺后授权余额不足",
            Self::Cash => "市库可支款不足",
            Self::Stoppage => "停工或生产受限",
            Self::Crew => "本区成年工不足",
            Self::Hours => "本区或市场工时不足",
            Self::Coal => "本地无足量可购煤",
            Self::Settlement => "工料报价或收付条件不足",
        }
    }
}

// Volatile, non-traded quantities. Never backfill a reason from a missing sale.
#[derive(Clone, Serialize)]
pub(crate) struct Reading {
    pub outcome: Outcome,
    gross_kwh: i64,
    cellar_kwh: i64,
    station_lighting_floor_kwh: i64,
    unassigned_kwh: i64,
}

impl Reading {
    pub(crate) fn new(outcome: Outcome) -> Self {
        let running = i64::from(matches!(outcome, Outcome::Ran | Outcome::AlreadyRan));
        Self { outcome, gross_kwh: running * GROSS_KWH, cellar_kwh: running * CELLAR_KWH,
            station_lighting_floor_kwh: running * STATION_FLOOR_KWH,
            unassigned_kwh: running * UNASSIGNED_KWH }
    }
}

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
    pub(crate) fn exhausted(&self) -> bool { self.rows.len() >= WATCHES }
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
