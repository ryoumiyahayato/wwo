//! One resident account per catchment and social class. Only posted funds
//! can pay for orders, including the first day's purchases.
use super::{Account, Ledger, PaymentLeg, CURRENCY, MAX_AMOUNT};
use crate::formal_save::invalid;
use std::{collections::BTreeMap, io};

const CLASSES: [usize; 5] = [0, 1, 2, 3, 4];
const WORKERS: usize = 0;
const PROPRIETORS: usize = 3;

pub(super) fn owner(center: &str, class: usize) -> String {
    format!("cohort:producers:{center}:{class}")
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Wallet {
    pub cash: i64,
    pub available: i64,
    pub income: i64,
    pub producer_income: i64,
    /// Subset of income already in the wallet; never another credit.
    pub property_income: i64,
}

impl Ledger {
    /// Issue once at minute zero and distribute the whole voucher atomically.
    /// Opening cash earns no producer claim and is never counted as income.
    pub(crate) fn open_household_accounts(&mut self, center: &str, cash: [i64; 5]) -> io::Result<()> {
        let owners = CLASSES.map(|c| owner(center, c));
        let accounts = owners.each_ref().map(|owner| format!("account:{owner}"));
        if center.is_empty() || self.last_minute != 0 || CLASSES.iter().any(|&c| {
            !(0..=MAX_AMOUNT).contains(&cash[c]) || self.accounts.contains_key(&accounts[c])
                || self.default_account(&owners[c]).is_some()
        }) {
            return Err(invalid("invalid or repeated household endowment"));
        }
        let batch = format!("opening:households:{center}");
        let total = cash.iter().sum::<i64>();
        if total > 0 {
            self.issue_currency(&format!("issuance:{batch}"), super::SOURCE, total, 0)?;
        }
        let ids = owners.each_ref().map(|owner| format!("opening:{owner}"));
        let mut legs = Vec::new();
        for c in CLASSES {
            self.insert_account(accounts[c].clone(), Account::new(&owners[c], "r1_cohort", 0));
            if cash[c] > 0 {
                legs.push(PaymentLeg { id: &ids[c], from: super::SOURCE, to: &accounts[c],
                    amount: cash[c], kind: "opening_cash", reference: &owners[c] });
            }
        }
        if total > 0 {
            if let Err(error) = self.batch_payment(&batch, &legs, 0, &BTreeMap::new()) {
                self.rollback_issue(super::SOURCE, 0);
                for account in &accounts { self.remove_account(account); }
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn validate_cohort(&self, owner: &str, id: &str) -> io::Result<()> {
        if let Some(row) = self.accounts.get(id) {
            if row.owner != owner || row.role != "r1_cohort" || row.denomination != CURRENCY {
                return Err(invalid("wrong producer household account"));
            }
        } else if self.default_account(owner).is_some() {
            return Err(invalid("producer household already has a different account"));
        }
        Ok(())
    }

    /// The price engine gets a read-only quote. Holds and the income/savings
    /// split are taken from the same account as the eventual debit.
    pub(crate) fn household_wallets(&self, center: &str, minute: i64) -> io::Result<[Wallet; 5]> {
        let mut books = [Wallet::default(); 5];
        for c in CLASSES {
            let owner = owner(center, c);
            let account = format!("account:{owner}");
            self.validate_cohort(&owner, &account)?;
            if let Some(row) = self.accounts.get(&account) {
                let book = &mut books[c];
                book.cash = row.balance;
                book.available = row.balance - row.reserved;
                // Daily checkout includes property payments posted between boundaries.
                // Yesterday's closing producer payout is already in closing_income.
                let day = crate::formal_clock::MINUTES_PER_DAY;
                let cutoff = if minute % day == 0 { minute - day } else { minute - 1 };
                for r in self.personal_receipts(&owner).take_while(|r| r.minute > cutoff)
                    .filter(|r| r.incoming && r.minute <= minute)
                {
                    match r.kind {
                        "dividend" | "lease_rent" | "bond_interest" | "private_loan_interest" =>
                            book.property_income = book.property_income.saturating_add(r.amount),
                        "producer_receipts" if r.minute == minute => book.producer_income += r.amount,
                        "wage" if r.minute == minute => book.income += r.amount,
                        _ => {}
                    }
                }
                book.income = book.income.saturating_add(book.producer_income)
                    .saturating_add(book.property_income);
            }
        }
        Ok(books)
    }

    /// The collector remits the full invoice immediately. LocalMarket already
    /// recognizes these sales, so they must never also enter receipts_due.
    pub(crate) fn pay_household_orders(
        &mut self, center: &str, market: &str, minute: i64, spent: [i64; 5],
    ) -> io::Result<()> {
        let batch = format!("household-retail:{center}:{minute}");
        let redemption = format!("producer-receipts:retail:{center}:{minute}");
        if self.has_payment_batch(&batch) || self.payment(&redemption).is_some()
            || self.money.ids.contains(&redemption) || spent.iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
        {
            return Err(invalid("invalid or repeated household settlement"));
        }
        let total = spent.iter().sum::<i64>();
        if total == 0 { return Ok(()); }
        if self.accounts[super::SOURCE].balance > MAX_AMOUNT - total {
            return Err(invalid("household remittance exceeds clearing capacity"));
        }
        let accounts = CLASSES.map(|c| format!("account:{}", owner(center, c)));
        let seller = format!("account:market_receipts:{market}");
        let ids = CLASSES.map(|c| format!("{batch}:{c}"));
        let mut legs = Vec::new();
        for c in CLASSES {
            if spent[c] == 0 { continue; }
            self.validate_cohort(&owner(center, c), &accounts[c])?;
            legs.push(PaymentLeg { id: &ids[c], from: &accounts[c], to: &seller,
                amount: spent[c], kind: "purchase", reference: center });
        }
        let new_market = !self.accounts.contains_key(&seller);
        self.ensure_market_seller(market)?;
        if let Err(error) = self.batch_payment(&batch, &legs, minute, &BTreeMap::new()) {
            if new_market { self.remove_account(&seller); }
            return Err(error);
        }
        // The preceding batch supplied the funds. The redemption ID was
        // checked before debiting anyone, including after a native replay.
        self.transfer(&redemption, &seller, super::SOURCE, total, minute, "producer_receipts", center)
    }

    /// Move the existing spendable share with its households. This is neither
    /// income at the destination nor another retail purchase at the origin.
    pub(crate) fn move_household_savings(&mut self, origin: &str, destination: &str,
        reservation: u64, minute: i64, amounts: [i64; 5]) -> io::Result<()> {
        if amounts == [0; 5] { return Ok(()); }
        let batch = format!("cohort-migration:{reservation}");
        let ids = CLASSES.map(|c| format!("{batch}:{c}"));
        let from = CLASSES.map(|c| format!("account:{}", owner(origin, c)));
        let to = CLASSES.map(|c| format!("account:{}", owner(destination, c)));
        let mut legs = Vec::new();
        for c in CLASSES {
            if amounts[c] == 0 { continue; }
            self.validate_cohort(&owner(origin, c), &from[c])?;
            self.validate_cohort(&owner(destination, c), &to[c])?;
            legs.push(PaymentLeg { id: &ids[c], from: &from[c], to: &to[c],
                amount: amounts[c], kind: "cohort_migration", reference: origin });
        }
        let mut created = Vec::new();
        for c in CLASSES {
            if amounts[c] > 0 && !self.accounts.contains_key(&to[c]) {
                self.insert_account(to[c].clone(), Account::new(&owner(destination, c), "r1_cohort", 0));
                created.push(&to[c]);
            }
        }
        if let Err(error) = self.batch_payment(&batch, &legs, minute, &BTreeMap::new()) {
            for account in created { self.remove_account(account); }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn pay_private_income(&mut self, account: &str, center: &str, site: &str,
        minute: i64, amount: i64, kind: &str) -> io::Result<()> {
        let class = match kind {
            "dividend" => PROPRIETORS,
            "wage" => WORKERS,
            _ => return Err(invalid("invalid household distribution")),
        };
        if !self.accounts.get(account).is_some_and(|a| a.role == "r1_firm" && a.denomination == CURRENCY) {
            return Err(invalid("missing private operating account"));
        }
        let id = format!("private-{kind}:{site}:{minute}");
        let owner = owner(center, class);
        let to = format!("account:{owner}");
        self.validate_cohort(&owner, &to)?;
        let created = !self.accounts.contains_key(&to);
        if created { self.insert_account(to.clone(), Account::new(&owner, "r1_cohort", 0)); }
        if let Err(error) = self.transfer(&id, account, &to, amount, minute, kind, site) {
            if created { self.remove_account(&to); }
            return Err(error);
        }
        Ok(())
    }
}
