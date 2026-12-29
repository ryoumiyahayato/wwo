//! Insolvency is confined to enrolled borrowers. Opening zero-cash plants are not bankrupt.
use super::{private_credit::*, invalid, MINUTES_PER_DAY};
use crate::formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT};
use std::{collections::BTreeMap, io};

const FILING_DAYS: u32 = 30;

fn next_short_day(last_review: i64, day: i64, previous: u32) -> u32 {
    if day == last_review + 1 { previous.saturating_add(1) } else { 1 }
}

fn renewals(loans: &BTreeMap<String, EnterpriseLoan>, day: i64) -> std::collections::BTreeSet<&String> {
    loans.values().filter(|l| !l.closed && l.issued_day == day && l.order.purpose == LoanPurpose::WorkingCapital)
        .map(|l| &l.order.borrower).collect()
}

impl PrivateCredit {
    #[cfg(test)]
    pub(crate) fn open_insolvencies(&mut self, ledger: &Ledger, day: i64) -> Vec<String> {
        self.review_arrears(ledger, day, &self.debts_due(day))
    }
    pub(super) fn debts_due(&self, day: i64) -> BTreeMap<String, i128> {
        let mut dues = BTreeMap::new();
        for loan in self.loans.values().filter(|l| !l.closed && l.personal.is_none()) {
            // Quote the same coupon before normal collection so the bank
            // cannot take the estate's cash ahead of tax on filing day.
            let mut quote = loan.clone();
            quote.accrue(day.min(quote.maturity_day + 3 * i64::from(quote.order.period_days)));
            *dues.entry(quote.order.borrower.clone()).or_default() += i128::from(quote.payment_due(day));
        }
        dues
    }
    // These firms cannot service even a partial ordinary installment after
    // today's review unless the entire shortfall is cured first.
    pub(super) fn filings_if_short(&self, day: i64) -> std::collections::BTreeSet<&String> {
        let mut at_risk: std::collections::BTreeSet<_> = self.sites.iter().filter_map(|(id, site)|
            (site.status == EnterpriseStatus::Operating && !self.cases.contains_key(id)
                && next_short_day(self.insolvency_review_day, day, site.illiquid_days) >= FILING_DAYS)
                .then_some(id)).collect();
        if !at_risk.is_empty() {
            for id in renewals(&self.loans, day) { at_risk.remove(id); }
        }
        at_risk
    }
    pub(super) fn review_arrears(&mut self, ledger: &Ledger, day: i64, dues: &BTreeMap<String,i128>) -> Vec<String> {
        if day <= self.insolvency_review_day { return Vec::new(); }
        let mut opened = Vec::new();
        let renewed = renewals(&self.loans, day);
        for (id, site) in &mut self.sites {
            if site.status != EnterpriseStatus::Operating || self.cases.contains_key(id) { continue; }
            let due = dues.get(id).copied().unwrap_or_default();
            let cash = ledger.default_account(&site.firm).map_or(0, |b| b.available);
            site.illiquid_days = if due <= i128::from(cash) || renewed.contains(id) { 0 }
                else { next_short_day(self.insolvency_review_day, day, site.illiquid_days) };
            if site.illiquid_days >= FILING_DAYS {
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
        self.distribute_claims(ledger, borrower, day, finalize, None)
    }
    pub(super) fn distribute_claims(&mut self, ledger: &mut Ledger, borrower: &str, day: i64, finalize: bool,
        lot: Option<(&mut super::auction::Lot, &mut crate::formal_wages::WageClaims)>) -> io::Result<()> {
        let case = self.cases.get(borrower).ok_or_else(|| invalid("unknown estate"))?;
        let site = self.sites.get(borrower).ok_or_else(|| invalid("unknown estate site"))?;
        let balance = ledger.default_account(&site.firm).ok_or_else(|| invalid("estate account missing"))?;
        let cash = balance.available;
        let from = balance.account_id.to_owned();
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        let mut principal = BTreeMap::new();
        let mut interest = BTreeMap::new();
        for (id, loan) in self.loans.iter().filter(|(_, l)| l.order.borrower == borrower) {
            if lot.as_ref().is_some_and(|(lot,_)| !lot.loans.contains(id)) { continue; }
            principal.insert(id.clone(), loan.remaining_principal + loan.written_off);
            interest.insert(id.clone(), loan.accrued_interest - loan.paid_interest);
        }
        if let Some((lot, _)) = lot.as_ref() {
            for id in &lot.loans {
                if let Some(kit) = self.retrofits.get(id) {
                    if kit.borrower != borrower || kit.default_day.is_none()
                        || !ledger.has_default(&kit.issue_id()) || principal.contains_key(id)
                        || kit.estate_day.is_some_and(|d| d != case.opened_day) {
                        return Err(invalid("invalid retrofit estate claim"));
                    }
                    principal.insert(id.clone(), kit.remaining_principal());
                    interest.insert(id.clone(), kit.due(day).1);
                }
            }
        }
        let mut flows = Vec::new();
        let mut awards = BTreeMap::new();
        if let Some((lot, _)) = lot.as_ref() {
            awards = lot.allocate(cash, &mut principal, &mut interest);
            for (id, &amount) in &awards {
                if amount == 0 { continue; }
                let bill = &lot.claims[id];
                let to = ledger.default_account(&bill.creditor).ok_or_else(|| invalid("missing creditor"))?;
                let receipt = format!("private_credit:claim:{borrower}:{}:{id}:{}", case.opened_day, bill.paid);
                if self.flows.contains_key(&receipt) { return Err(invalid("duplicate estate claim")); }
                flows.push(Cashflow { id: receipt, from: from.clone(), to: to.account_id.into(), amount,
                    minute, kind: bill.kind.payment().into(), reference: id.clone(), external_order: false });
            }
        } else {
            principal = apportion(&principal, cash);
            interest = apportion(&interest, cash - principal.values().sum::<i64>());
        }
        let recovered = principal.values().sum::<i64>();
        let closing = finalize && lot.is_none() && principal.keys().any(|id| !self.loans[id].closed);
        // An acquired estate also uses this sequence for late cash refunds.
        if lot.is_none() && !closing && recovered == 0 && !interest.values().any(|n| *n > 0)
            && !(case.acquirer.is_some() && cash > 0) {
            return Ok(());
        }
        let batch = case.recovery_batch.checked_add(1)
            .ok_or_else(|| invalid("estate recovery batch sequence exhausted"))?;
        if case.principal_recovered > MAX_AMOUNT - recovered {
            return Err(invalid("estate principal recovery exceeds bounds"));
        }

        // Stage only affected contracts and bank totals. Posting one leg at a
        // time would change the pro-rata weights on retry after a failed leg.
        let mut loans = BTreeMap::new();
        let mut kits = BTreeMap::new();
        let mut banks = BTreeMap::new();
        let mut written_off = 0i64;
        for (id, paid) in principal {
            let lender = match self.retrofits.get(&id) {
                Some(kit) => &kit.lender,
                None => &self.loans[&id].order.lender,
            };
            let bank = self.banks.get(lender).ok_or_else(|| invalid("estate creditor missing"))?;
            let (loss, income) = banks.entry(lender.clone()).or_insert((bank.principal_written_off, bank.interest_received));
            for (amount, prefix, kind) in [(paid, "recovery", "loan_repayment"),
                (interest[&id], "estate_interest", "private_loan_interest")] {
                if amount == 0 { continue; }
                let receipt = format!("private_credit:{prefix}:{id}:{day}:{batch}");
                if self.flows.contains_key(&receipt) { return Err(invalid("estate receipt already posted")); }
                flows.push(Cashflow { id: receipt, from: from.clone(), to: bank.account.clone(), amount,
                    minute, kind: kind.into(), reference: id.clone(), external_order: false });
            }
            // Late recoveries reverse the exact loss previously recognized.
            // Only the funded legs above move cash. The write-off never does.
            *income += interest[&id];
            if let Some(mut kit) = self.retrofits.get(&id).cloned() {
                let prior = kit.written_off();
                kit.estate_day = Some(case.opened_day);
                kit.paid_principal += paid;
                kit.paid_interest += interest[&id];
                *loss += kit.written_off() - prior;
                written_off += kit.written_off();
                kits.insert(id, kit);
            } else {
                let mut loan = self.loans[&id].clone();
                let reversal = paid.min(loan.written_off);
                loan.written_off -= reversal;
                loan.remaining_principal -= paid - reversal;
                loan.paid_principal += paid;
                loan.paid_interest += interest[&id];
                *loss -= reversal;
                if finalize && !loan.closed {
                    *loss += loan.remaining_principal;
                    loan.written_off += loan.remaining_principal;
                    loan.remaining_principal = 0;
                    loan.closed = true;
                }
                written_off += loan.written_off;
                loans.insert(id, loan);
            }
            if [*loss, *income, written_off].iter().any(|n| !(0..=MAX_AMOUNT).contains(n)) {
                return Err(invalid("estate loss or bank income exceeds bounds"));
            }
        }
        if !flows.is_empty() {
            let legs: Vec<_> = flows.iter().map(|f| PaymentLeg { id: &f.id, from: &f.from, to: &f.to,
                amount: f.amount, kind: &f.kind, reference: &f.reference }).collect();
            // Post all classes of the estate waterfall in one batch.
            ledger.batch_payment(&format!("private_credit:service:estate:{borrower}:{day}:{batch}"),
                &legs, minute, &BTreeMap::new())?;
        }
        if let Some((lot, wages)) = lot {
            for (id, amount) in awards {
                let bill = lot.claims.get_mut(&id).unwrap();
                bill.paid += amount;
                bill.written_off = bill.amount - bill.paid;
                if id.starts_with("work:") { wages.settle_insolvent_work(&id, amount); }
            }
        }
        self.loans.extend(loans);
        self.retrofits.extend(kits);
        for flow in flows { self.flows.insert(flow.id.clone(), flow); }
        let case = self.cases.get_mut(borrower).unwrap();
        case.recovery_batch = batch;
        case.principal_recovered += recovered;
        case.principal_written_off = written_off;
        for (id, &(loss, income)) in &banks {
            let bank = self.banks.get_mut(id).unwrap();
            bank.principal_written_off = loss;
            bank.interest_received = income;
        }
        for id in banks.keys() { self.update_reserve(ledger, id)?; }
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
        let cash = row.balance(ledger).unwrap().cash;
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
            let cash = row.balance(ledger).unwrap().available;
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
        if row.status == BankStatus::Insolvent {
            if row.withdrawal_requests.is_empty() { return self.update_reserve(ledger, bank); }
            self.banks.get_mut(bank).unwrap().status = BankStatus::WindingDown;
        }
        let row = &self.banks[bank];
        let balance = row.balance(ledger).unwrap();
        let cash = balance.cash;
        let winding = row.status == BankStatus::WindingDown;
        let outstanding = row.corridor_face > 0 || self.loans.values().any(|l| l.order.lender == bank && !l.closed)
            || self.clearings.values().any(|c| c.unmatured_for(bank))
            || self.sea_bills.exposed(bank);
        // Long-dated receivables postpone final haircut/closure, not interim
        // pro-rata distributions of actual cash. No new lending during wind-down.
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
            if let Some(request) = row.withdrawal_requests.get_mut(&owner) { *request = (*request - amount).max(0); }
        }
        let row = self.banks.get_mut(bank).unwrap();
        row.withdrawal_requests.retain(|_, amount| *amount > 0);
        if winding && !outstanding {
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
        if !matches!(row.status, BankStatus::WindingDown | BankStatus::Closed)
            || row.deposit_total() != 0 || row.deposit_haircuts != 0 { return Ok(()); }
        let cash = row.balance(ledger).unwrap().available;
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
