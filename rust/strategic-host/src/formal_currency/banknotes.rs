//! Disjoint metal stocks measured in minor units of value. Banknotes are
//! bearer claims outside M0. Cash trades use the existing settlement ledger.
use super::{fraction, invalid, InitialWorld, Ledger, BP, MAX_AMOUNT};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[path = "banknotes/settlement.rs"]
mod settlement;
#[path = "banknotes/reserves.rs"]
mod reserves;
#[path = "banknotes/specie_points.rs"]
mod specie_points;
#[path = "banknotes/portfolio.rs"]
mod portfolio;
#[cfg(test)]
#[path = "banknotes/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "banknotes/reserve_tests.rs"]
mod reserve_tests;
#[path = "banknotes/world.rs"]
mod world;
#[path = "banknotes/sovereign.rs"]
mod sovereign;
pub use sovereign::SovereignRating;

#[cfg(test)]
pub(in crate::formal_bootstrap) fn subscription_eligible(issuer: &str) -> bool {
    sovereign::permits_subscription(issuer)
}

const DEALER: &str = "market:specie_exchange";
const RUN_BP: i64 = 2_500;
const RESUME_BP: i64 = 4_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Metal {
    Gold,
    Silver,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Specie {
    pub gold: i64,
    pub silver: i64,
}

impl Specie {
    fn at(&mut self, metal: Metal) -> &mut i64 {
        match metal {
            Metal::Gold => &mut self.gold,
            Metal::Silver => &mut self.silver,
        }
    }
    fn valid(self) -> bool {
        [self.gold, self.silver]
            .into_iter()
            .all(|n| (0..=MAX_AMOUNT).contains(&n))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Wallet {
    pub specie: Specie,
    pub notes: BTreeMap<String, i64>,
}

impl Wallet {
    pub fn face(&self, government: &str) -> i64 {
        self.notes.get(government).copied().unwrap_or(0)
    }
    fn set_face(&mut self, government: &str, amount: i64) {
        if amount == 0 {
            self.notes.remove(government);
        } else {
            self.notes.insert(government.into(), amount);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Suspension {
    War,
    Deflation,
    Default,
    RateShock,
    Run,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rating {
    Aaa,
    A,
    B,
    C,
    Suspended,
    Unissued,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quote {
    pub reserves: Specie,
    pub outstanding: i64,
    pub gold_cover_bp: Option<i64>,
    pub rating: Rating,
    pub suspension: Option<Suspension>,
    pub price_bp: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Issuer {
    reserves: Specie,
    liability: i64,
    issued: i64,
    retired: i64,
    // Cumulative primary-market legs. No secondary transfer can change these.
    subscribed: Specie,
    paid_out: Specie,
    suspension: Option<Suspension>,
    // Continued nonpayment erodes the secondary bid for up to 100 days.
    suspended_days: u8,
    prices: Vec<i64>,
    last_rate_bp: u16,
    stress: Option<Suspension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sovereign: Option<sovereign::Standing>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Book {
    issuers: BTreeMap<String, Issuer>,
    dealer: Wallet,
    holders: BTreeMap<String, Wallet>,
    #[serde(default)]
    clearing: reserves::Clearing,
    #[serde(default)]
    specie_shipping: specie_points::Clearing,
    cash_sequence: u64,
    cash: i64,
}

fn move_units(from: &mut i64, to: &mut i64, n: i64) -> io::Result<()> {
    if !(1..=MAX_AMOUNT).contains(&n) || *from < n || *to > MAX_AMOUNT - n {
        return Err(invalid(
            "insufficient free currency or amount out of bounds",
        ));
    }
    *from -= n;
    *to += n;
    Ok(())
}

impl Issuer {
    // Development assumptions. Split existing bimetallic value 4:1. Two
    // thirds go to the issuer. Higher income raises assumed demand for
    // notes relative to the same stock. No historical claims are implied.
    fn opening_terms(stock: i64, income: u64) -> (Specie, i64) {
        let silver = stock / 5;
        let reserves = Specie {
            gold: (stock - silver) * 2 / 3,
            silver: silver * 2 / 3,
        };
        let face = fraction(
            reserves.gold + reserves.silver,
            7_000 + income.min(6_000) as i64,
            BP,
        );
        (reserves, face)
    }

    fn funded(&self, stock: i64, income: u64, net: Specie) -> bool {
        let (opening, face) = Self::opening_terms(stock, income);
        if !self.subscribed.valid() || !self.paid_out.valid() || self.issued < face {
            return false;
        }
        let new_face = self.issued - face;
        let received = self.subscribed.gold + self.subscribed.silver;
        let paid = self.paid_out.gold + self.paid_out.silver;
        // Each issue rounds 102% up, each positive redemption rounds the
        // prevailing 82–102% bid down. Allow for separate one-unit lots.
        received >= new_face + ((new_face + 49) / 50)
            && received <= new_face * 2
            && paid >= self.retired / 2
            && paid <= fraction(self.retired, 10_200, BP)
            && opening.gold + self.subscribed.gold + net.gold == self.reserves.gold + self.paid_out.gold
            && opening.silver + self.subscribed.silver + net.silver
                == self.reserves.silver + self.paid_out.silver
    }

    fn open(stock: i64, income: u64, dealer: &mut Wallet, id: &str) -> Self {
        let silver = stock / 5;
        let gold = stock - silver;
        let (reserves, face) = Self::opening_terms(stock, income);
        dealer.specie.gold += gold - reserves.gold;
        dealer.specie.silver += silver - reserves.silver;
        let mut bank = Self {
            reserves,
            liability: 0,
            issued: 0,
            retired: 0,
            subscribed: Specie::default(),
            paid_out: Specie::default(),
            suspension: None,
            suspended_days: 0,
            prices: Vec::new(),
            last_rate_bp: 0,
            stress: None,
            sovereign: None,
        };

        if face > 0 {
            bank.issue(dealer, id, face).expect("bounded opening issue");
        }
        bank
    }

    fn issue(&mut self, wallet: &mut Wallet, id: &str, face: i64) -> io::Result<()> {
        if !(1..=MAX_AMOUNT - self.issued).contains(&face) {
            return Err(invalid("invalid banknote issue"));
        }
        self.issued += face;
        self.liability += face;
        wallet.set_face(id, wallet.face(id) + face);
        Ok(())
    }
    fn cancel(&mut self, wallet: &mut Wallet, id: &str, face: i64) -> io::Result<()> {
        if !(1..=wallet.face(id)).contains(&face) {
            return Err(invalid("insufficient notes"));
        }
        self.retired += face;
        self.liability -= face;
        wallet.set_face(id, wallet.face(id) - face);
        Ok(())
    }
    fn cover(&self) -> Option<i64> {
        (self.liability > 0).then(|| fraction(self.reserves.gold, BP, self.liability))
    }
    fn wartime_shortfall(&self) -> bool {
        self.liability > 0
            && fraction(self.reserves.gold + self.reserves.silver, BP, self.liability) < RUN_BP
    }

    fn can_resume(&self) -> bool {
        self.cover().is_none_or(|bp| bp >= RESUME_BP)
    }

    fn settle_suspension(&mut self, emergency: Option<Suspension>) {
        // Old war stops can clear at the next safe close. Other grounds
        // retain the existing mandate and resumption rules.
        if self.suspension == Some(Suspension::War) && emergency.is_none() && self.can_resume() {
            self.suspension = None;
            self.suspended_days = 0;
        } else {
            self.suspension = self.suspension.or(emergency);
        }
        if self.suspension.is_some() {
            self.suspended_days = (self.suspended_days + 1).min(100);
        }
    }

    // Scenario discount window: neutral at 70% gold cover. Blend in
    // observed loan rates; a policy move itself is not a market rate shock.
    fn discount_bp(&self) -> i64 {
        let cover = self.cover().unwrap_or(7_000);
        (500 + (7_000 - cover) / 6 + i64::from(self.last_rate_bp) / 4).clamp(50, 1_800)
    }

    fn quote(&self, emergency: Option<Suspension>, credit: u16, sovereign: SovereignRating) -> Quote {
        let gold_cover_bp = self.cover();
        let cover = gold_cover_bp.unwrap_or(BP);
        let suspension = self.suspension.or(emergency);
        let fiscal = fraction(cover.min(BP), i64::from(credit), BP);
        let quality = fraction(fiscal, sovereign.credit_bp(), BP);
        let (rating, price_bp) = if suspension.is_some() {
            let penalty = if emergency.is_some() { 1_000 } else { 0 };
            (
                Rating::Suspended,
                3_000 + quality / 2 - penalty - 10 * i64::from(self.suspended_days),
            )
        } else if self.liability == 0 {
            (Rating::Unissued, BP)
        } else {
            let grade = match quality {
                9_000.. => Rating::Aaa,
                7_500.. => Rating::A,
                5_000.. => Rating::B,
                _ => Rating::C,
            };
            (grade, 8_200 + quality / 5)
        };
        Quote {
            reserves: self.reserves,
            outstanding: self.liability,
            gold_cover_bp,
            rating,
            suspension,
            price_bp,
        }
    }

    fn observe(&mut self, prices: i64, rate: u16, defaulted: bool) {
        let deflation =
            self.prices.len() == 7 && i128::from(prices) * 100 <= i128::from(self.prices[0]) * 85;
        if self.prices.len() == 7 {
            self.prices.remove(0);
        }
        self.prices.push(prices);
        self.stress = if defaulted {
            Some(Suspension::Default)
        } else if deflation {
            Some(Suspension::Deflation)
        } else if rate >= 2_000 || rate.saturating_sub(self.last_rate_bp) >= 1_000 {
            Some(Suspension::RateShock)
        } else {
            None
        };
        self.last_rate_bp = rate;
    }
}

pub(super) fn window_counter() -> String { Ledger::market_account_id(DEALER) }

impl InitialWorld {
    pub(in crate::formal_bootstrap::finance) fn rediscount_mandates(&self) -> BTreeMap<String,String> {
        self.currency_units().into_iter().filter(|(id,_)| sovereign::has_rediscount(id))
            .map(|(id,unit)|(unit,id)).collect()
    }

    pub(in crate::formal_bootstrap::finance) fn rediscount_quote(&self, unit: &str) -> Option<(String,u16,i64)> {
        let id = self.rediscount_mandates().remove(unit)?;
        let book = self.finance.currency.as_ref()?;
        let bank = book.issuers.get(&id)?;
        if bank.liability == 0 || book.cash != self.ledger.market_cash(DEALER) { return None; }
        let floor = (i128::from(bank.liability)*i128::from(RUN_BP)+9_999)/10_000;
        let room = (i128::from(bank.reserves.gold)-floor).max(0) as i64;
        // Do not let a fiscal default finance another advance, but a run on
        // solvent domestic banks is precisely when the window is needed.
        let funding = if bank.suspension == Some(Suspension::Default) || self.financial_emergency(&id,bank) == Some(Suspension::Default) { 0 }
            else { room.min(book.cash) };
        Some((id,bank.discount_bp() as u16,funding))
    }

    pub(in crate::formal_bootstrap::finance) fn preflight_window_return(&self,id:&str,n:i64)->io::Result<()> {
        let book = self.finance.currency.as_ref().ok_or_else(||invalid("missing rediscount issuer book"))?;
        let bank = book.issuers.get(id).ok_or_else(||invalid("unknown rediscount issuer"))?;
        if n<=0 || book.cash != self.ledger.market_cash(DEALER) || book.cash>MAX_AMOUNT-n || bank.reserves.gold>MAX_AMOUNT-n {
            return Err(invalid("invalid rediscount reserve return"));
        }
        Ok(())
    }

    // Called only after the matching cash leg committed. A draw sequesters
    // issuer gold; collection releases exactly the original gold, not fees.
    pub(in crate::formal_bootstrap::finance) fn post_window_gold(&mut self,id:&str,delta:i64) {
        let book=self.finance.currency.as_mut().expect("preflighted rediscount");
        book.issuers.get_mut(id).expect("preflighted issuer").reserves.gold += delta;
        book.cash=self.ledger.market_cash(DEALER);
    }
}
