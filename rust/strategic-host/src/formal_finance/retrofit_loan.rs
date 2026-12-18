//! A financed kit is paid in full at dispatch. Its receivable stays outside
//! the ordinary insolvency queue until the liquidation engine takes it over.
use super::{invalid, private_credit::*, InitialWorld, MINUTES_PER_DAY};
use crate::{
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Exception, PaymentLeg, MAX_AMOUNT},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

// Scenario terms, using the rolling credit rate and a 365-day year.
pub const PERIODS: i64 = 24;
pub const PERIOD_DAYS: i64 = 30;
pub const RATE_BP: i64 = 800;
const DEN: i128 = 365 * 10_000;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RetrofitLoan {
    pub kit: String,
    pub borrower: String,
    pub firm: String,
    pub lender: String,
    pub issued_day: i64,
    pub invoice: i64,
    pub principal: i64,
    pub total_due: i64,
    pub paid_principal: i64,
    pub paid_interest: i64,
    pub first_overdue_day: Option<i64>,
    pub default_day: Option<i64>,
    /// After filing, unpaid principal is written off, recoverable only by this estate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estate_day: Option<i64>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct RetrofitClaim<'a> {
    pub loan: &'a RetrofitLoan,
    pub principal: i64,
    pub unpaid_interest: i64,
}

fn advance(invoice: i64) -> i64 {
    invoice * 7 / 10
}

// Solve the annuity in minor units. Carry fractional interest across
// coupons and spread centime rounding across the entire payment stream.
fn cumulative(principal: i64, total: i64, periods: i64) -> (i64, i64) {
    let mut interest = 0i128;
    let mut redeemed = 0;
    for n in 1..=periods {
        interest += i128::from(principal - redeemed) * i128::from(PERIOD_DAYS * RATE_BP);
        redeemed = total * n / PERIODS - (interest / DEN) as i64;
    }
    // Moving the schedule by one centime can also shift fractional
    // interest across a whole-centime boundary. Settle that rounding
    // difference in the final coupon, preserving the quoted total.
    if periods == PERIODS && redeemed >= principal {
        (principal, total - principal)
    } else {
        (redeemed, (interest / DEN) as i64)
    }
}

fn annuity(principal: i64) -> i64 {
    let (mut low, mut high) = (principal, principal * 2);
    while low < high {
        let mid = (low + high) / 2;
        if cumulative(principal, mid, PERIODS).0 < principal {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

impl RetrofitLoan {
    pub(super) fn issue_id(&self) -> String {
        format!("private_credit:issue:{}", self.kit)
    }

    pub fn remaining_principal(&self) -> i64 {
        self.principal - self.paid_principal
    }

    pub fn written_off(&self) -> i64 {
        if self.estate_day.is_some() {
            self.remaining_principal()
        } else {
            0
        }
    }

    pub fn due(&self, day: i64) -> (i64, i64) {
        let elapsed = self
            .default_day
            .unwrap_or(day)
            .min(day)
            .saturating_sub(self.issued_day);
        let (principal, interest) = cumulative(
            self.principal,
            self.total_due,
            (elapsed / PERIOD_DAYS).clamp(0, PERIODS),
        );
        (
            (principal - self.paid_principal).max(0),
            (interest - self.paid_interest).max(0),
        )
    }

    fn settle(&mut self, day: i64, cash: i64) -> (i64, i64) {
        let (debt, coupon) = self.due(day);
        let interest = cash.min(coupon);
        let principal = (cash - interest).min(debt);
        self.paid_interest += interest;
        self.paid_principal += principal;
        if (principal, interest) == (debt, coupon) {
            self.first_overdue_day = None;
        } else {
            let start = self.first_overdue_day.get_or_insert(day);
            if day - *start >= (DEFAULT_PERIODS_IN_ARREARS - 1) * PERIOD_DAYS {
                self.default_day = Some(day);
            }
        }
        (principal, interest)
    }
}

impl PrivateCredit {
    pub fn retrofit_loans(&self) -> impl Iterator<Item = &RetrofitLoan> {
        self.retrofits.values()
    }

    pub fn retrofit_default_claims(&self) -> impl Iterator<Item = RetrofitClaim<'_>> {
        self.retrofit_loans()
            .filter(|l| l.estate_day.is_none())
            .filter_map(|loan| {
                Some(RetrofitClaim {
                    principal: loan.remaining_principal(),
                    unpaid_interest: loan.due(loan.default_day?).1,
                    loan,
                })
            })
    }

    pub(super) fn retrofit_exposure(&self, lender: &str, borrower: &str) -> i64 {
        self.retrofit_loans()
            .filter(|l| l.lender == lender && l.borrower == borrower && l.estate_day.is_none())
            .map(RetrofitLoan::remaining_principal)
            .sum()
    }

    pub(super) fn portfolio(&self, bank: &str) -> (i128, i128) {
        self.loans()
            .filter(|l| l.order.lender == bank && !l.closed)
            .map(|l| (l.remaining_principal, l.first_overdue_day))
            .chain(
                self.retrofit_loans()
                    .filter(|l| l.lender == bank && l.estate_day.is_none())
                    .map(|l| (l.remaining_principal(), l.first_overdue_day)),
            )
            .fold((0, 0), |(all, late), (amount, overdue)| {
                (
                    all + i128::from(amount),
                    late + if overdue.is_some() {
                        i128::from(amount)
                    } else {
                        0
                    },
                )
            })
    }
}

pub(in crate::formal_bootstrap) struct Offer {
    lender: String,
    limit: i64,
}

impl Offer {
    pub(in crate::formal_bootstrap) fn budget(&self, own: i64) -> i64 {
        (own * 10 / 3).min(own + self.limit).min(MAX_AMOUNT)
    }

    pub(in crate::formal_bootstrap) fn contract(
        &self,
        plant: &IndustrialPlant,
        kit: &str,
        day: i64,
        invoice: i64,
        own: i64,
    ) -> Option<RetrofitLoan> {
        let principal = advance(invoice);
        if principal > self.limit || invoice - principal > own || principal < PERIODS {
            return None;
        }
        Some(RetrofitLoan {
            kit: kit.into(),
            borrower: plant.organization(),
            firm: plant.firm(),
            lender: self.lender.clone(),
            issued_day: day,
            invoice,
            principal,
            total_due: annuity(principal),
            paid_principal: 0,
            paid_interest: 0,
            first_overdue_day: None,
            default_day: None,
            estate_day: None,
        })
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn retrofit_offer(
        &self,
        plant: &IndustrialPlant,
    ) -> Option<Offer> {
        let credit = self.private_credit();
        let org = plant.organization();
        if credit.banks.contains_key(&org)
            || credit.cases.contains_key(&org)
            || credit
                .sites
                .get(&org)
                .is_some_and(|s| s.operator != org || s.status != EnterpriseStatus::Operating)
            || credit.loans().any(|l| {
                l.order.borrower == org && (l.written_off > 0 || l.first_overdue_day.is_some())
            })
            || credit.retrofit_loans().any(|l| {
                l.borrower == org && (l.default_day.is_some() || l.remaining_principal() > 0)
            })
        {
            return None;
        }
        credit
            .banks()
            .filter_map(|bank| {
                let id = &bank.organization;
                if bank.status != BankStatus::Operating
                    || self.player_directs(id)
                    || self.crisis_bank_restricted(id)
                    || self.organization(id)?.unit != plant.polity
                {
                    return None;
                }
                bank.check_reserve(&self.ledger).ok()?;
                let balance = self.ledger.default_account(&bank.owner())?;
                let used: i64 = credit
                    .loans()
                    .filter(|l| !l.closed && l.order.lender == *id && l.order.borrower == org)
                    .map(|l| l.remaining_principal)
                    .sum();
                let limit = (bank.single_borrower_limit() - used)
                    .min(balance.available)
                    .min(balance.cash - bank.reserve_commitment());
                (limit >= PERIODS).then(|| Offer {
                    lender: id.clone(),
                    limit,
                })
            })
            .max_by_key(|o| o.limit)
    }

    pub(in crate::formal_bootstrap) fn service_retrofits(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let due: Vec<_> = self
            .private_credit()
            .retrofit_loans()
            .filter(|l| {
                l.default_day.is_none()
                    && l.remaining_principal() > 0
                    && day > l.issued_day
                    && (l.first_overdue_day.is_some() || (day - l.issued_day) % PERIOD_DAYS == 0)
            })
            .map(|l| l.kit.clone())
            .collect();
        for key in due {
            let mut loan = self.private_credit().retrofits[&key].clone();
            let batch = format!("retrofit-service:{key}:{day}");
            if self.ledger.has_payment_batch(&batch) {
                continue;
            }
            let bank = &self.private_credit().banks[&loan.lender];
            bank.check_reserve(&self.ledger)?;
            let balance = self
                .ledger
                .default_account(&loan.firm)
                .ok_or_else(|| invalid("missing retrofit payer"))?;
            let payer = balance.account_id;
            let cash = if self.wages.unpaid_for(payer) > 0 {
                0
            } else {
                (balance.available - self.ledger.dividend_guard(payer, &loan.firm)).max(0)
            };
            let (principal, interest) = loan.settle(day, cash);
            if bank.interest_received > MAX_AMOUNT - interest {
                return Err(invalid("retrofit interest exceeds bank limits"));
            }
            let flows: Vec<_> = [
                ("private_loan_interest", interest),
                ("loan_repayment", principal),
            ]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(kind, amount)| Cashflow {
                id: format!("private_credit:{kind}:{key}:{day}"),
                from: payer.into(),
                to: bank.account.clone(),
                amount,
                minute,
                kind: kind.into(),
                reference: key.clone(),
                external_order: false,
            })
            .collect();
            let legs: Vec<_> = flows.iter().map(|f| f.leg()).collect();
            self.finance.trade_ledger(&mut self.ledger)?.batch_payment(
                &batch,
                &legs,
                minute,
                &BTreeMap::new(),
            )?;
            if loan.default_day.is_some() {
                self.ledger
                    .mark_exception(&loan.issue_id(), Exception::Default)?;
            }
            let credit = &mut self.finance.private_credit;
            let lender = loan.lender.clone();
            credit.banks.get_mut(&lender).unwrap().interest_received += interest;
            for f in flows {
                credit.flows.insert(f.id.clone(), f);
            }
            credit.retrofits.insert(key, loan);
            credit.update_reserve(&mut self.ledger, &lender)?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_retrofits(&self) -> io::Result<()> {
        let credit = self.private_credit();
        let bad = || invalid("retrofit credit differs from freight, contract or settlement");
        for (key, loan) in &credit.retrofits {
            let bank = credit.banks.get(&loan.lender).ok_or_else(bad)?;
            let plant = &self
                .enterprises
                .lines
                .get(&loan.firm)
                .ok_or_else(bad)?
                .plant;
            let payer = plant.account();
            let issue = credit.flows.get(&loan.issue_id()).ok_or_else(bad)?;
            if key != &loan.kit
                || loan.borrower != plant.organization()
                || loan.borrower == loan.lender
                || !self
                    .ledger
                    .has_payment_batch(&format!("retrofit-funding:{key}"))
                || !(0..=self.clock.current_day()).contains(&loan.issued_day)
                || !(1..=MAX_AMOUNT).contains(&loan.invoice)
                || loan.principal != advance(loan.invoice)
                || loan.principal < PERIODS
                || loan.total_due != annuity(loan.principal)
                || self.retrofit_invoice(key, &loan.firm, loan.issued_day) != Some(loan.invoice)
                || issue.from != bank.account
                || issue.to != payer
                || issue.kind != "loan_issue"
                || issue.amount != loan.principal
                || issue.reference != *key
                || issue.minute != loan.issued_day * MINUTES_PER_DAY
            {
                return Err(bad());
            }
            let mut replay = RetrofitLoan {
                paid_principal: 0,
                paid_interest: 0,
                first_overdue_day: None,
                default_day: None,
                ..loan.clone()
            };
            let mut count = 1;
            let last = self
                .clock
                .current_day()
                .min(loan.issued_day + PERIOD_DAYS * (PERIODS + DEFAULT_PERIODS_IN_ARREARS));
            for day in loan.issued_day + PERIOD_DAYS..=last {
                if replay.default_day.is_some() || replay.remaining_principal() == 0 {
                    break;
                }
                if replay.first_overdue_day.is_none() && (day - loan.issued_day) % PERIOD_DAYS != 0
                {
                    continue;
                }
                let mut paid = |kind: &str| -> io::Result<i64> {
                    let id = format!("private_credit:{kind}:{key}:{day}");
                    let Some(f) = credit.flows.get(&id) else {
                        return Ok(0);
                    };
                    if f.kind != kind
                        || f.from != payer
                        || f.to != bank.account
                        || f.reference != *key
                        || f.minute != day * MINUTES_PER_DAY
                    {
                        return Err(bad());
                    }
                    count += 1;
                    Ok(f.amount)
                };
                let principal = paid("loan_repayment")?;
                let interest = paid("private_loan_interest")?;
                if replay.settle(day, principal + interest) != (principal, interest) {
                    return Err(bad());
                }
            }
            let estate = self
                .auctions()
                .listings()
                .map(|(_, lot)| lot)
                .chain(self.auctions().sales().map(|(lot, _)| lot))
                .find(|lot| lot.loans.contains(key));
            if loan.estate_day != estate.map(|lot| lot.listed) {
                return Err(bad());
            }
            if let Some(lot) = estate {
                let default = replay.default_day.ok_or_else(bad)?;
                if default > lot.listed || lot.firm != loan.firm {
                    return Err(bad());
                }
                for f in credit.flows.values().filter(|f| {
                    f.reference == *key
                        && (f.id.starts_with("private_credit:recovery:")
                            || f.id.starts_with("private_credit:estate_interest:"))
                }) {
                    let day = f.minute / MINUTES_PER_DAY;
                    if f.from != payer
                        || f.to != bank.account
                        || day < lot.listed
                        || lot.sale.as_ref().is_some_and(|s| day > s.day)
                    {
                        return Err(bad());
                    }
                    match f.kind.as_str() {
                        "loan_repayment"
                            if f.id.starts_with("private_credit:recovery:")
                                && f.amount <= replay.remaining_principal() =>
                        {
                            replay.paid_principal += f.amount
                        }
                        "private_loan_interest"
                            if f.id.starts_with("private_credit:estate_interest:")
                                && f.amount <= replay.due(default).1 =>
                        {
                            replay.paid_interest += f.amount
                        }
                        _ => return Err(bad()),
                    }
                    count += 1;
                }
            }
            if replay != *loan
                || count
                    != credit
                        .flows
                        .values()
                        .filter(|f| f.reference == *key)
                        .count()
                || loan.default_day.is_some() && !self.ledger.has_default(&loan.issue_id())
            {
                return Err(bad());
            }
        }
        Ok(())
    }
}

impl Cashflow {
    pub(in crate::formal_bootstrap) fn leg(&self) -> PaymentLeg<'_> {
        PaymentLeg {
            id: &self.id,
            from: &self.from,
            to: &self.to,
            amount: self.amount,
            kind: &self.kind,
            reference: &self.reference,
        }
    }
}

impl RetrofitLoan {
    pub(in crate::formal_bootstrap) fn funding(
        &self,
        credit: &PrivateCredit,
        payer: &str,
    ) -> Cashflow {
        Cashflow {
            id: self.issue_id(),
            from: credit.banks[&self.lender].account.clone(),
            to: payer.into(),
            amount: self.principal,
            minute: self.issued_day * MINUTES_PER_DAY,
            kind: "loan_issue".into(),
            reference: self.kit.clone(),
            external_order: false,
        }
    }
}
