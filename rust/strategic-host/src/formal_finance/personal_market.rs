//! Player orders, not administrative overrides. Cash is always in centimes;
//! all sellable and pledged stock is a view of the existing FIFO lots.
//! A lien survives missed coupons and default; daily service keeps trying
//! against actual free cash. Only full settlement releases collateral.
//! Personal debts are not put through industrial liquidation or written off.
use super::{fraction, invalid, local_id, private_credit::*, InitialWorld, BP};
use crate::{formal_ledger::{PaymentLeg, MAX_AMOUNT}, formal_macro::PRICE_SCALE};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

// Same 8% annual, four weekly coupons as the bank's rolling facility.
// A personal line is limited to half of unencumbered cash at origination.
// Only one personal facility can be open across all banks at a time.
const RATE_BP: u16 = 800;
const PERIOD: u32 = 7;
const PERIODS: u32 = 4;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StockPledge {
    pub good: String,
    pub quantity_milli: i64,
    pub price_ticks: i64,
}

impl StockPledge {
    fn value(&self) -> io::Result<i64> {
        let value = i128::from(self.quantity_milli) * i128::from(self.price_ticks)
            / (1000 * i128::from(PRICE_SCALE));
        i64::try_from(value).ok().filter(|n| (1..=MAX_AMOUNT).contains(n))
            .ok_or_else(|| invalid("invalid pledge valuation"))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalSecurity {
    pub center: String,
    pub pledge: Option<StockPledge>,
}

impl InitialWorld {
    fn personal_location(&self) -> io::Result<(String, String)> {
        self.ensure_no_incomplete_day()?;
        let place = self.player_current_place().ok_or_else(|| invalid("player is not present"))?;
        let unit = self.population_unit_at(place).ok_or_else(|| invalid("no market here"))?;
        Ok((unit.to_owned(), self.stock_center(unit, place)))
    }

    /// Immediate execution: callers cannot supply prices, a source of funds,
    /// somebody else's identity or a remote stock center.
    pub fn buy_personal_spot(&mut self, request: &str, good: &str, quantity_milli: i64) -> io::Result<i64> {
        let (unit, center) = self.personal_location()?;
        let quote = self.retail_quote_at(&unit, &center, good, quantity_milli)?;
        let market = &self.macro_economy.markets()[&unit];
        let local = &self.macro_economy.local[&center];
        let quantity = quantity_milli as f64 / 1000.;
        for stock in [local.goods[good].inventory, market.commodities[good].inventory] {
            if !stock.is_finite() || stock < quantity || ((stock - (stock - quantity)) * 1000.).round() as i64 != quantity_milli {
                return Err(invalid("insufficient or imprecise physical stock"));
            }
        }
        if self.next_living_record >= MAX_AMOUNT as u64 || local.receipts_due > MAX_AMOUNT - quote.amount_centimes
            || self.ledger.payment_minute(&format!("purchase:personal_life:{}", self.next_living_record)).is_some() {
            return Err(invalid("personal receipt bound or conflict"));
        }
        let market_id = market.id.clone();
        self.buy_local_stock(&market_id, good, quantity_milli, quote.unit_centimes, request)
    }

    pub fn sell_personal_spot(&mut self, request: &str, good: &str, quantity_milli: i64) -> io::Result<i64> {
        let (unit, center) = self.personal_location()?;
        if request.is_empty() || request.len() > 128
            || self.settled_purchase_requests.get(&self.player).is_some_and(|ids| ids.contains(request))
            || !(1..=self.holding_milli(good)).contains(&quantity_milli) {
            return Err(invalid("invalid sale ID or insufficient unpledged stock"));
        }
        // Same local posted ticks as retail; floor what we pay, ceil what
        // we charge. Splitting lots cannot turn rounding into free income.
        let bid = self.freight_bid_at(&unit, &center, good, quantity_milli)?;
        let amount = bid.amount_centimes;
        let sale = format!("spot-sale:{}:{request}", self.player);
        self.macro_economy.receive_personal_stock(&unit, bid, &mut self.ledger, &self.player,
            &sale, self.clock.snapshot().total_minutes)?;
        self.holdings.get_mut(&self.player).unwrap().get_mut(good).unwrap().withdraw(quantity_milli);
        self.settled_purchase_requests.entry(self.player.clone()).or_default().insert(request.into());
        Ok(amount)
    }

    /// Free quantity is holding_milli; add the lien for total ownership.
    pub fn pledged_milli(&self, good: &str) -> i64 {
        self.holdings.get(&self.player).and_then(|row| row.get(good)).map_or(0, |lot| lot.pledged_milli)
    }

    /// Returns the durable contract ID. None requests unsecured credit.
    pub fn request_personal_loan(&mut self, request: &str, lender: &str, principal: i64,
        collateral: Option<(&str, i64)>) -> io::Result<String> {
        let (unit, center) = self.personal_location()?;
        let bank = self.private_credit().banks.get(lender).ok_or_else(|| invalid("unknown commercial bank"))?;
        let org = self.organization(lender).ok_or_else(|| invalid("missing bank registration"))?;
        let account = self.balance().ok_or_else(|| invalid("no personal cash account"))?;
        if !local_id(request) || request.len() > 128 || org.unit != unit || self.stock_center(&unit, &org.place) != center
            || self.crisis_bank_restricted(lender) || self.player_directs(lender)
            || self.private_credit().loans().any(|loan| !loan.closed && self.estate_owner(&loan.order.borrower) == self.player)
            || self.private_credit().flows.values().any(|f| f.kind == "bank_capital" && f.from == account.account_id && f.to == bank.account) {
            return Err(invalid("remote, restricted, related or duplicate credit application"));
        }
        let pledge = if let Some((good, quantity_milli)) = collateral {
            if !self.macro_economy.purchasable(good) || !(1..=self.holding_milli(good)).contains(&quantity_milli) {
                return Err(invalid("insufficient free collateral"));
            }
            let price = self.local_market_quote(&unit, &center, good)?.unit_centimes;
            let price_ticks = self.macro_economy.local[&center].goods[good].price_ticks_at(price);
            Some(StockPledge { good: good.into(), quantity_milli, price_ticks })
        } else {
            if principal > account.available / 2 { return Err(invalid("personal credit exceeds cash-based limit")); }
            None
        };
        let value = pledge.as_ref().map(StockPledge::value).transpose()?;
        let borrower_account = account.account_id.to_owned();
        let id = format!("personal_{request}");
        let order = LoanOrder { id: id.clone(), lender: lender.into(), borrower: self.player.clone(), principal,
            annual_rate_bp: RATE_BP, period_days: PERIOD, periods: PERIODS, purpose: LoanPurpose::WorkingCapital };
        if !(1..=MAX_AMOUNT / 4).contains(&principal) || !order.earns_interest() {
            return Err(invalid("personal loan would not earn a whole centime"));
        }
        self.finance.private_credit.issue_funded(&mut self.ledger, order, self.clock.snapshot().total_minutes,
            borrower_account, value, Some(PersonalSecurity { center, pledge }))?;
        if let Some((good, n)) = collateral {
            self.holdings.get_mut(&self.player).unwrap().get_mut(good).unwrap().pledged_milli = n;
        }
        Ok(id)
    }

    /// Optional early payoff. Scheduled amortization uses normal daily service.
    /// Both legs settle together, including when the bank is winding down.
    pub fn repay_personal_loan(&mut self, id: &str) -> io::Result<i64> {
        self.ensure_no_incomplete_day()?;
        if !self.player_alive() { return Err(invalid("current borrower unavailable")); }
        let payer = self.balance().ok_or_else(|| invalid("missing current borrower account"))?.account_id.to_owned();
        let minute = self.clock.snapshot().total_minutes;
        let credit = &mut self.finance.private_credit;
        let loan = credit.loans.get(id).filter(|l| l.personal.is_some() && !l.closed
            && self.estates.entitled_at(&l.order.borrower, &self.player, minute))
            .ok_or_else(|| invalid("no open loan held by this person"))?;
        let bank = &credit.banks[&loan.order.lender];
        // No release or new holds can intervene before update_reserve, whose
        // new amount is capped at the post-payment balance.
        bank.check_reserve(&self.ledger)?;
        let interest = loan.accrued_interest - loan.paid_interest;
        let principal = loan.remaining_principal;
        if interest > MAX_AMOUNT - bank.interest_received { return Err(invalid("bank interest exceeds bounds")); }
        let mut flows = Vec::new();
        for (kind, amount) in [("private_loan_interest", interest), ("loan_repayment", principal)] {
            if amount > 0 {
                flows.push(Cashflow { id: format!("private_credit:payoff:{kind}:{id}"),
                    from: payer.clone(), to: bank.account.clone(), amount, minute,
                    kind: kind.into(), reference: id.into(), external_order: false });
            }
        }
        let legs: Vec<_> = flows.iter().map(|f| PaymentLeg { id: &f.id, from: &f.from, to: &f.to,
            amount: f.amount, kind: &f.kind, reference: &f.reference }).collect();
        self.ledger.batch_payment(&format!("personal-payoff:{id}"), &legs, minute, &BTreeMap::new())?;
        for f in flows { credit.flows.insert(f.id.clone(), f); }
        let loan = credit.loans.get_mut(id).unwrap();
        let lender = loan.order.lender.clone();
        loan.paid_principal += principal;
        loan.remaining_principal = 0;
        loan.paid_interest += interest;
        loan.first_overdue_day = None;
        loan.closed = true;
        credit.banks.get_mut(&lender).unwrap().interest_received += interest;
        credit.update_reserve(&mut self.ledger, &lender)?;
        self.release_closed_pledge(id);
        Ok(principal + interest)
    }

    fn release_closed_pledge(&mut self, id: &str) {
        let loan = &self.finance.private_credit.loans[id];
        if let Some(pledge) = loan.personal.as_ref().and_then(|s| s.pledge.as_ref()).filter(|_| loan.closed) {
            let owner = self.estates.stock_custodian(&loan.order.borrower);
            self.holdings.get_mut(owner).unwrap().get_mut(&pledge.good).unwrap().pledged_milli -= pledge.quantity_milli;
        }
    }

    pub(super) fn service_funded_loans(&mut self, day: i64) -> io::Result<()> {
        let active: Vec<_> = self.private_credit().loans()
            .filter(|l| !l.closed && l.personal.as_ref().is_some_and(|s| s.pledge.is_some()))
            .map(|l| l.order.id.clone()).collect();
        self.fund_inherited_coupons(day)?;
        self.finance.private_credit.service(&mut self.ledger, day)?;
        for id in active { self.release_closed_pledge(&id); }
        Ok(())
    }

    pub(super) fn validate_personal_loan(&self, loan: &EnterpriseLoan) -> io::Result<()> {
        let o = &loan.order;
        let security = loan.personal.as_ref().unwrap();
        let bank = self.organization(&o.lender).ok_or_else(|| invalid("unknown personal lender"))?;
        if !o.id.strip_prefix("personal_").is_some_and(|id| id.len() <= 128 && local_id(id))
            || !self.identities.contains_key(&o.borrower)
            || self.ledger.default_account(&o.borrower).is_none_or(|a| a.account_id != loan.borrower_account)
            || !self.macro_economy.markets().contains_key(&bank.unit) || self.stock_center(&bank.unit, &bank.place) != security.center
            || o.purpose != LoanPurpose::WorkingCapital || !(1..=MAX_AMOUNT / 4).contains(&o.principal)
            || (o.annual_rate_bp, o.period_days, o.periods) != (RATE_BP, PERIOD, PERIODS) || !o.earns_interest()
            || (!loan.closed && loan.last_accrual_day != self.clock.current_day().min(loan.maturity_day.saturating_add(3 * i64::from(PERIOD))))
            || loan.written_off != 0 || loan.closed != (loan.remaining_principal == 0 && loan.accrued_interest == loan.paid_interest) {
            return Err(invalid("invalid saved personal loan"));
        }
        let value = if let Some(p) = &security.pledge {
            if !self.macro_economy.purchasable(&p.good) || !(1..=MAX_AMOUNT).contains(&p.quantity_milli)
                || p.price_ticks < PRICE_SCALE || o.principal > fraction(p.value()?, COLLATERAL_LENDING_BP, BP) {
                return Err(invalid("invalid personal collateral"));
            }
            p.value()?
        } else { 0 };
        let coverage = (i128::from(value) * i128::from(BP) / i128::from(o.principal)).min(i128::from(MAX_AMOUNT)) as i64;
        if loan.collateral_coverage_bp != coverage || loan.credit_rating != (if o.principal <= value / 2 { 800 } else { 600 }) {
            return Err(invalid("personal credit coverage mismatch"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn restore_personal_pledges(&mut self) -> io::Result<()> {
        let mut borrowers = BTreeSet::new();
        for loan in self.finance.private_credit.loans().filter(|l| !l.closed) {
            let Some(security) = &loan.personal else { continue };
            let owner = &loan.order.borrower;
            if !borrowers.insert(owner) { return Err(invalid("duplicate personal facility")); }
            if let Some(p) = &security.pledge {
                let lot = self.holdings.get_mut(self.estates.stock_custodian(owner)).and_then(|goods| goods.get_mut(&p.good))
                    .filter(|lot| lot.available() >= p.quantity_milli)
                    .ok_or_else(|| invalid("unbacked personal pledge"))?;
                lot.pledged_milli += p.quantity_milli;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "personal_market_tests.rs"]
mod tests;
