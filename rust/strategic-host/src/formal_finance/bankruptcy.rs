//! Insolvency is confined to enrolled borrowers. Opening zero-cash plants are not bankrupt.
use super::{private_credit::*, invalid, MINUTES_PER_DAY};
use crate::formal_ledger::Ledger;
use std::{collections::BTreeMap, io};

impl PrivateCredit {
    pub(crate) fn open_insolvencies(&mut self, ledger: &Ledger, day: i64) -> Vec<String> {
        if day <= self.insolvency_review_day { return Vec::new(); }
        let mut opened = Vec::new();
        for (id, site) in &mut self.sites {
            if site.status != EnterpriseStatus::Operating || self.cases.contains_key(id) { continue; }
            let debts: Vec<_> = self.loans.values().filter(|l| l.order.borrower == *id && !l.closed).collect();
            if debts.is_empty() { site.illiquid_days = 0; continue; }
            let due: i128 = debts.iter().map(|l| i128::from((l.scheduled_principal(day) - l.paid_principal).max(0))).sum();
            let cash = ledger.default_account(&site.firm).map_or(0, |b| b.available);
            // Sustained negative net liquid assets, not negative cash on the opening date.
            site.illiquid_days = if i128::from(cash) < due { site.illiquid_days.saturating_add(1) } else { 0 };
            let persistent_default = debts.iter().any(|l| l.first_overdue_day.is_some_and(|start|
                day - start >= i64::from(l.order.period_days) * (DEFAULT_PERIODS_IN_ARREARS - 1)));
            if persistent_default || site.illiquid_days >= 30 {
                site.status = EnterpriseStatus::Administration;
                site.employed = 0;
                opened.push(id.clone());
                self.cases.insert(id.clone(), BankruptcyCase { organization: id.clone(), opened_day: day,
                    resolved_day: None, acquirer: None, proceeds: 0, principal_recovered: 0, principal_written_off: 0,
                    workers_at_filing: site.staffed_positions, workers_retained: 0, workers_released: 0,
                    ..BankruptcyCase::default() });
            }
        }
        self.insolvency_review_day = day;
        opened
    }
    /// Senior loan claims share the estate pro rata; book losses remove claims, never cash.
    pub(crate) fn distribute_estate(&mut self, ledger: &mut Ledger, borrower: &str, day: i64, finalize: bool) -> io::Result<()> {
        let site = &self.sites[borrower];
        let from = ledger.default_account(&site.firm).unwrap().account_id.to_owned();
        let cash = ledger.default_account(&site.firm).unwrap().available;
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        // Reserve an identity even when a later leg fails. A retry then pays
        // only the remaining claims under a fresh batch, including on this day.
        let case = self.cases.get_mut(borrower).unwrap();
        let batch = case.recovery_batch.checked_add(1)
            .ok_or_else(|| invalid("estate recovery batch sequence exhausted"))?;
        case.recovery_batch = batch;
        let claims: BTreeMap<_, _> = self.loans.iter().filter(|(_, l)| l.order.borrower == borrower)
            .map(|(id, l)| (id.clone(), l.remaining_principal + l.written_off)).filter(|(_, q)| *q > 0).collect();
        for (id, amount) in apportion(&claims, cash) {
            if amount == 0 { continue; }
            let loan = &self.loans[&id];
            let lender = loan.order.lender.clone();
            let to = self.banks[&lender].account.clone();
            if !self.pay(ledger, &format!("recovery:{id}:{day}:{batch}"), &from, &to, amount,
                minute, "loan_repayment", &id)? {
                return Err(invalid("estate recovery batch contains an already posted payment"));
            }
            let loan = self.loans.get_mut(&id).unwrap();
            let written = amount.min(loan.written_off);
            loan.written_off -= written;
            self.banks.get_mut(&lender).unwrap().principal_written_off -= written;
            loan.remaining_principal -= amount - written;
            loan.paid_principal += amount;
            let case = self.cases.get_mut(borrower).unwrap();
            case.principal_recovered += amount;
            case.principal_written_off -= written;
        }
        // Principal is pari passu; accrued contractual interest follows before
        // any residual working cash can pass to the asset acquirer.
        let interest_claims: BTreeMap<_, _> = self.loans.iter().filter(|(_, l)| l.order.borrower == borrower)
            .map(|(id, l)| (id.clone(), l.accrued_interest - l.paid_interest)).filter(|(_, n)| *n > 0).collect();
        let residual = ledger.default_account(&self.sites[borrower].firm).unwrap().available;
        for (id, amount) in apportion(&interest_claims, residual) {
            if amount == 0 { continue; }
            let lender = self.loans[&id].order.lender.clone();
            let to = self.banks[&lender].account.clone();
            if !self.pay(ledger, &format!("estate_interest:{id}:{day}:{batch}"), &from, &to, amount,
                minute, "private_loan_interest", &id)? {
                return Err(invalid("estate interest batch contains an already posted payment"));
            }
            self.loans.get_mut(&id).unwrap().paid_interest += amount;
            self.banks.get_mut(&lender).unwrap().interest_received += amount;
        }
        // Every planned payment above must have posted before closing claims.
        if finalize {
            for loan in self.loans.values_mut().filter(|l| l.order.borrower == borrower && !l.closed) {
                let loss = loan.remaining_principal;
                loan.written_off += loss;
                loan.remaining_principal = 0;
                loan.closed = true;
                self.banks.get_mut(&loan.order.lender).unwrap().principal_written_off += loss;
            }
        }
        self.cases.get_mut(borrower).unwrap().principal_written_off = self.loans.values()
            .filter(|l| l.order.borrower == borrower).map(|l| l.written_off).sum();
        let banks: Vec<_> = self.banks.keys().cloned().collect();
        for bank in banks { self.update_reserve(ledger, &bank)?; }
        Ok(())
    }
    pub(crate) fn request_withdrawal(&mut self, ledger: &mut Ledger, bank: &str, owner: &str, amount: i64) -> io::Result<()> {
        let row = self.banks.get_mut(bank).ok_or_else(|| invalid("unknown bank"))?;
        if amount <= 0 || amount > row.deposits.get(owner).copied().unwrap_or(0) || row.status == BankStatus::Closed {
            return Err(invalid("withdrawal exceeds the depositor's claim"));
        }
        // A request replaces this owner's outstanding request; repeated calls cannot multiply it.
        row.withdrawal_requests.insert(owner.into(), amount);
        self.update_reserve(ledger, bank)
    }
    pub(crate) fn withdrawal_capacity(&self, ledger: &Ledger, bank: &str, owner: &str) -> i64 {
        let row = &self.banks[bank];
        if matches!(row.status, BankStatus::Insolvent | BankStatus::Closed | BankStatus::WindingDown) { return 0; }
        let cash = ledger.default_account(&row.owner()).unwrap().cash;
        let others = row.withdrawal_requests.values().sum::<i64>() - row.withdrawal_requests.get(owner).copied().unwrap_or(0);
        let mut lo = 0;
        let mut hi = row.deposits.get(owner).copied().unwrap_or(0);
        while lo < hi {
            let amount = lo + (hi - lo + 1) / 2;
            let requests = others + amount;
            let reserve = row.policy.minimum_cash.max(ceil_fraction(row.deposit_total() - requests, i64::from(row.policy.reserve_bp), 10_000));
            if requests + reserve <= cash { lo = amount; } else { hi = amount - 1; }
        }
        lo
    }
    pub(crate) fn sweep_resolved_estates(&mut self, ledger: &mut Ledger, day: i64) -> io::Result<()> {
        let estates: Vec<_> = self.cases.iter().filter(|(_, c)| c.resolved_day.is_some()).map(|(id, _)| id.clone()).collect();
        for borrower in estates {
            let site = &self.sites[&borrower];
            if ledger.default_account(&site.firm).is_some_and(|account| account.available == 0) {
                continue;
            }
            self.distribute_estate(ledger, &borrower, day, true)?;
            let site = &self.sites[&borrower];
            let balance = ledger.default_account(&site.firm).unwrap();
            if self.cases[&borrower].acquirer.is_some() && balance.available > 0 && balance.account_id != site.settlement_account {
                if self.loans.values().any(|loan| loan.order.borrower == borrower
                    && (loan.remaining_principal > 0 || loan.written_off > 0 || loan.accrued_interest > loan.paid_interest)) {
                    return Err(invalid("estate has unpaid creditor claims before acquisition refund"));
                }
                let (from, to, amount) = (balance.account_id.to_owned(), site.settlement_account.clone(), balance.available);
                let batch = self.cases[&borrower].recovery_batch;
                let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
                if !self.pay(ledger, &format!("acquired_cash:{borrower}:{day}:{batch}"), &from, &to, amount,
                    minute, "asset_trade", &borrower)? {
                    return Err(invalid("acquisition residual batch was already posted"));
                }
            }
            if self.cases[&borrower].acquirer.is_none() {
                self.return_estate_equity(ledger, &borrower, day)?;
            }
        }
        Ok(())
    }
    pub(crate) fn settle_withdrawals(&mut self, ledger: &mut Ledger, bank: &str, day: i64) -> io::Result<()> {
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        let row = self.banks.get_mut(bank).ok_or_else(|| invalid("unknown bank"))?;
        let batch = row.withdrawal_batch.checked_add(1)
            .ok_or_else(|| invalid("bank withdrawal batch sequence exhausted"))?;
        row.withdrawal_batch = batch;
        let row = &self.banks[bank];
        if row.status == BankStatus::Closed {
            // Late estate recoveries belong first to depositors who suffered a haircut.
            let cash = ledger.default_account(&row.owner()).unwrap().available;
            let claims = row.deposit_haircut_claims.clone();
            let from = row.account.clone();
            for (owner, amount) in apportion(&claims, cash) {
                if amount == 0 { continue; }
                let to = ledger.default_account(&owner).unwrap().account_id.to_owned();
                if !self.pay(ledger, &format!("late_withdraw:{bank}:{owner}:{day}:{batch}"), &from, &to, amount,
                    minute, "bank_liquidation", bank)? {
                    return Err(invalid("late withdrawal batch contains an already posted payment"));
                }
                let row = self.banks.get_mut(bank).unwrap();
                *row.deposit_haircut_claims.get_mut(&owner).unwrap() -= amount;
                row.deposit_haircuts -= amount;
            }
            return self.return_closed_bank_equity(ledger, bank, day, batch);
        }
        if row.status == BankStatus::Insolvent { return self.update_reserve(ledger, bank); }
        let balance = ledger.default_account(&row.owner()).unwrap();
        let cash = balance.cash;
        let winding = row.status == BankStatus::WindingDown;
        let outstanding = self.loans.values().any(|l| l.order.lender == bank && !l.closed);
        if winding && outstanding { return self.update_reserve(ledger, bank); }
        let claims = if winding { row.deposits.clone() } else { row.withdrawal_requests.clone() };
        let total: i64 = claims.values().sum();
        let mut lo = 0;
        let mut hi = total.min(cash);
        while lo < hi {
            let amount = lo + (hi - lo + 1) / 2;
            let required = row.policy.minimum_cash.max(ceil_fraction(row.deposit_total() - amount, i64::from(row.policy.reserve_bp), 10_000));
            if winding || cash - amount >= required { lo = amount; } else { hi = amount - 1; }
        }
        let from = row.account.clone();
        if balance.reserved > 0 { ledger.release(&format!("private_credit:reserve:{bank}"), balance.reserved)?; }
        for (owner, amount) in apportion(&claims, lo) {
            if amount == 0 { continue; }
            let to = ledger.default_account(&owner).unwrap().account_id.to_owned();
            if !self.pay(ledger, &format!("withdraw:{bank}:{owner}:{day}:{batch}"), &from, &to, amount, minute,
                if winding { "bank_liquidation" } else { "bank_withdrawal" }, bank)? {
                return Err(invalid("withdrawal batch contains an already posted payment"));
            }
            let row = self.banks.get_mut(bank).unwrap();
            *row.deposits.get_mut(&owner).unwrap() -= amount;
            if let Some(request) = row.withdrawal_requests.get_mut(&owner) { *request -= amount; }
        }
        let row = self.banks.get_mut(bank).unwrap();
        row.withdrawal_requests.retain(|_, amount| *amount > 0);
        if winding {
            row.deposit_haircuts += row.deposit_total();
            row.deposit_haircut_claims = row.deposits.clone();
            row.deposits.clear();
            row.withdrawal_requests.clear();
            row.status = BankStatus::Closed;
        }
        self.update_reserve(ledger, bank)?;
        self.return_closed_bank_equity(ledger, bank, day, batch)
    }
    fn return_closed_bank_equity(&mut self, ledger: &mut Ledger, bank: &str, day: i64, batch: u64) -> io::Result<()> {
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        let row = &self.banks[bank];
        if row.status != BankStatus::Closed || row.deposit_haircuts != 0 { return Ok(()); }
        let cash = ledger.default_account(&row.owner()).unwrap().available;
        if cash == 0 { return Ok(()); }
        let from = row.account.clone();
        let mut shares = BTreeMap::new();
        for flow in self.flows.values().filter(|f| f.to == from && matches!(f.kind.as_str(), "bank_capital" | "bank_rescue")) {
            *shares.entry(flow.from.clone()).or_default() += flow.amount;
        }
        for (to, amount) in weighted_split(&shares, cash) {
            if amount == 0 { continue; }
            if !self.pay(ledger, &format!("bank_equity:{bank}:{to}:{day}:{batch}"), &from, &to,
                amount, minute, "bank_equity_return", bank)? {
                return Err(invalid("bank equity batch contains an already posted payment"));
            }
            self.banks.get_mut(bank).unwrap().equity_returned += amount;
        }
        Ok(())
    }
}
